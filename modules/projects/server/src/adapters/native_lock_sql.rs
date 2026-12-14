//! Owner-owned caller-unit lock statements for Projects.
//!
//! A lock kind is a fixed `SELECT ... FOR UPDATE/SHARE` or `LOCK TABLE`
//! statement. The owner plans it; the caller executes it on its already-open
//! unit, so lock order, transaction scope and result shape stay caller-owned.
//! No SQL is accepted from the wire and no lock is opened on a server
//! transaction.

/// A fixed lock statement and its exact positional bind count.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeLockStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
}

pub const PROJECTS_LOCK_ALERT_SOURCE: &str = "projects_lock_alert_source";
const SQL_PROJECTS_LOCK_ALERT_SOURCE: &str = "SELECT t.id,t.company_id,t.project_id,t.version,t.title,t.due_at,t.assignee_user_id,t.creator_user_id,t.state,(SELECT p.owner_user_id FROM staff_projects p WHERE p.id=t.project_id AND p.company_id=t.company_id) project_owner_id FROM staff_tasks t WHERE t.id=? AND t.company_id=? FOR UPDATE OF t";
const LOCK_PROJECTS_LOCK_ALERT_SOURCE: NativeLockStatement = NativeLockStatement { kind: PROJECTS_LOCK_ALERT_SOURCE, sql: SQL_PROJECTS_LOCK_ALERT_SOURCE, bind_count: 2 };

pub const PROJECTS_LOCK_PROJECT_SHARE: &str = "projects_lock_project_share";
const SQL_PROJECTS_LOCK_PROJECT_SHARE: &str = "SELECT id FROM staff_projects WHERE id=? AND company_id=? FOR SHARE";
const LOCK_PROJECTS_LOCK_PROJECT_SHARE: NativeLockStatement = NativeLockStatement { kind: PROJECTS_LOCK_PROJECT_SHARE, sql: SQL_PROJECTS_LOCK_PROJECT_SHARE, bind_count: 2 };

pub const PROJECTS_LOCK_ASSIGNMENT_SHARE: &str = "projects_lock_assignment_share";
const SQL_PROJECTS_LOCK_ASSIGNMENT_SHARE: &str = "SELECT id FROM assignments WHERE id=? FOR SHARE";
const LOCK_PROJECTS_LOCK_ASSIGNMENT_SHARE: NativeLockStatement = NativeLockStatement { kind: PROJECTS_LOCK_ASSIGNMENT_SHARE, sql: SQL_PROJECTS_LOCK_ASSIGNMENT_SHARE, bind_count: 1 };

pub const PROJECTS_LOCK_PROJECT_MEMBERS_SHARE: &str = "projects_lock_project_members_share";
const SQL_PROJECTS_LOCK_PROJECT_MEMBERS_SHARE: &str =
    "LOCK TABLE staff_projects,staff_project_members IN SHARE MODE";
const LOCK_PROJECTS_LOCK_PROJECT_MEMBERS_SHARE: NativeLockStatement = NativeLockStatement { kind: PROJECTS_LOCK_PROJECT_MEMBERS_SHARE, sql: SQL_PROJECTS_LOCK_PROJECT_MEMBERS_SHARE, bind_count: 0 };

pub const PROJECTS_LOCK_PROJECT_MEMBERS_SHARE_EXCLUSIVE: &str = "projects_lock_project_members_share_exclusive";
const SQL_PROJECTS_LOCK_PROJECT_MEMBERS_SHARE_EXCLUSIVE: &str = "LOCK TABLE staff_projects,staff_project_members IN SHARE ROW EXCLUSIVE MODE";
const LOCK_PROJECTS_LOCK_PROJECT_MEMBERS_SHARE_EXCLUSIVE: NativeLockStatement = NativeLockStatement { kind: PROJECTS_LOCK_PROJECT_MEMBERS_SHARE_EXCLUSIVE, sql: SQL_PROJECTS_LOCK_PROJECT_MEMBERS_SHARE_EXCLUSIVE, bind_count: 0 };

pub const PROJECTS_LOCK_PACKAGE_OBLIGATIONS: &str = "projects_lock_package_obligations";
const SQL_PROJECTS_LOCK_PACKAGE_OBLIGATIONS: &str = "LOCK TABLE staff_projects,staff_project_members,staff_project_milestones,staff_project_milestone_events,\n staff_project_milestone_dependencies,staff_project_task_packages,staff_project_work_logs,staff_project_work_log_events,\n staff_project_cost_allocations,staff_project_cost_allocation_events,staff_project_package_actuals,staff_project_package_events,\n staff_project_handoffs,command_receipts IN SHARE MODE";
const LOCK_PROJECTS_LOCK_PACKAGE_OBLIGATIONS: NativeLockStatement = NativeLockStatement { kind: PROJECTS_LOCK_PACKAGE_OBLIGATIONS, sql: SQL_PROJECTS_LOCK_PACKAGE_OBLIGATIONS, bind_count: 0 };

pub const PROJECTS_LOCK_TASK_SOURCE: &str = "projects_lock_task_source";
const SQL_PROJECTS_LOCK_TASK_SOURCE: &str = "SELECT id,company_id,branch_id,department_id,creator_user_id,assignee_user_id,project_id,template_id,schedule_id,state,version FROM staff_tasks WHERE id=? AND company_id=? FOR UPDATE";
const LOCK_PROJECTS_LOCK_TASK_SOURCE: NativeLockStatement = NativeLockStatement { kind: PROJECTS_LOCK_TASK_SOURCE, sql: SQL_PROJECTS_LOCK_TASK_SOURCE, bind_count: 2 };

const LOCKS: &[NativeLockStatement] = &[
    LOCK_PROJECTS_LOCK_ALERT_SOURCE,
    LOCK_PROJECTS_LOCK_PROJECT_SHARE,
    LOCK_PROJECTS_LOCK_ASSIGNMENT_SHARE,
    LOCK_PROJECTS_LOCK_PROJECT_MEMBERS_SHARE,
    LOCK_PROJECTS_LOCK_PROJECT_MEMBERS_SHARE_EXCLUSIVE,
    LOCK_PROJECTS_LOCK_PACKAGE_OBLIGATIONS,
    LOCK_PROJECTS_LOCK_TASK_SOURCE,
];

/// Resolve an owner lock kind. `None` for every unregistered discriminator.
pub fn lock_statement(kind: &str) -> Option<&'static NativeLockStatement> {
    LOCKS.iter().find(|statement| statement.kind == kind)
}

/// Whether a discriminator is an owner lock kind (never a read or guard kind).
pub fn is_lock(kind: &str) -> bool {
    lock_statement(kind).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locks_are_fixed_caller_unit_selects_or_table_locks() {
        assert_eq!(LOCKS.len(), 7);
        for lock in LOCKS {
            let upper = lock.sql.to_ascii_uppercase();
            assert!(
                (upper.starts_with("SELECT ")
                    && (upper.ends_with("FOR UPDATE")
                        || upper.ends_with("FOR UPDATE OF T")
                        || upper.ends_with("FOR SHARE")))
                    || upper.starts_with("LOCK TABLE "),
                "{}",
                lock.kind
            );
            assert!(!upper.contains("INSERT"), "{}", lock.kind);
            assert!(!upper.contains("DELETE"), "{}", lock.kind);
            assert!(!upper.contains("PG_ADVISORY_XACT_LOCK"), "{}", lock.kind);
            assert_eq!(lock.sql.matches('?').count(), lock.bind_count, "{}", lock.kind);
            assert_eq!(lock_statement(lock.kind).map(|item| item.kind), Some(lock.kind));
        }
        assert!(is_lock(PROJECTS_LOCK_ALERT_SOURCE));
        assert!(!is_lock("projects_rd_task_image"));
        assert!(lock_statement("projects_lock_unknown").is_none());
    }

    #[test]
    fn retired_lock_literals_and_binds_match() {
        let cases = [
            (
                PROJECTS_LOCK_ALERT_SOURCE,
                "SELECT t.id,t.company_id,t.project_id,t.version,t.title,t.due_at,t.assignee_user_id,t.creator_user_id,t.state,(SELECT p.owner_user_id FROM staff_projects p WHERE p.id=t.project_id AND p.company_id=t.company_id) project_owner_id FROM staff_tasks t WHERE t.id=? AND t.company_id=? FOR UPDATE OF t",
                2usize,
            ),
            (
                PROJECTS_LOCK_PROJECT_SHARE,
                "SELECT id FROM staff_projects WHERE id=? AND company_id=? FOR SHARE",
                2,
            ),
            (
                PROJECTS_LOCK_ASSIGNMENT_SHARE,
                "SELECT id FROM assignments WHERE id=? FOR SHARE",
                1,
            ),
            (
                PROJECTS_LOCK_PROJECT_MEMBERS_SHARE,
                "LOCK TABLE staff_projects,staff_project_members IN SHARE MODE",
                0,
            ),
            (
                PROJECTS_LOCK_PROJECT_MEMBERS_SHARE_EXCLUSIVE,
                "LOCK TABLE staff_projects,staff_project_members IN SHARE ROW EXCLUSIVE MODE",
                0,
            ),
            (
                PROJECTS_LOCK_TASK_SOURCE,
                "SELECT id,company_id,branch_id,department_id,creator_user_id,assignee_user_id,project_id,template_id,schedule_id,state,version FROM staff_tasks WHERE id=? AND company_id=? FOR UPDATE",
                2,
            ),
        ];
        for (kind, literal, binds) in cases {
            let lock = lock_statement(kind).expect("lock kind");
            assert_eq!(lock.sql, literal, "{kind}");
            assert_eq!(lock.bind_count, binds, "{kind}");
            assert_eq!(lock.sql.matches('?').count(), binds, "{kind}");
        }
        let package = lock_statement(PROJECTS_LOCK_PACKAGE_OBLIGATIONS).expect("package lock");
        assert_eq!(package.bind_count, 0);
        assert_eq!(package.sql.len(), 409);
        assert!(package.sql.starts_with("LOCK TABLE staff_projects,staff_project_members,staff_project_milestones,staff_project_milestone_events,\n"));
        assert!(package.sql.ends_with("staff_project_handoffs,command_receipts IN SHARE MODE"));
    }

    #[test]
    fn project_members_locks_are_served_from_the_owner_registry() {
        let cases = [
            (PROJECTS_LOCK_PROJECT_MEMBERS_SHARE, "LOCK TABLE staff_projects,staff_project_members IN SHARE MODE"),
            (PROJECTS_LOCK_PROJECT_MEMBERS_SHARE_EXCLUSIVE, "LOCK TABLE staff_projects,staff_project_members IN SHARE ROW EXCLUSIVE MODE"),
        ];
        for (kind, sql) in cases {
            let lock = lock_statement(kind).expect("registry lock kind");
            assert_eq!(lock.sql, sql, "{kind}");
            assert_eq!(lock.bind_count, 0, "{kind}");
            assert!(is_lock(kind), "{kind}");
            let upper = lock.sql.to_ascii_uppercase();
            assert!(upper.starts_with("LOCK TABLE "), "{kind}");
            assert!(!upper.contains("INSERT"), "{kind}");
            assert!(!upper.contains("DELETE"), "{kind}");
        }
    }
}

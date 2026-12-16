//! Owner-owned caller-unit guard predicates for Manage ERPX. The mounted
//! `/manage/guard-plan` route resolves an allow-listed kind here and returns
//! the exact boolean predicate; the caller folds it into the unchanged
//! transaction-local Workflow `command_assertions` insert. Guards acquire no
//! transaction and carry no evidence of their own.

use crate::adapters::native_owner_read_sql::NativeManageReadStatement;

/// Native successor of the TypeScript `beta-team` open-invitation guard.
/// The caller binds `[id, email, now]`.
pub const ME_GD_INVITATION_OPEN: &str = "manage_guard_invitation_open";
const SQL_GUARD_INVITATION_OPEN: &str = "EXISTS(SELECT 1 FROM beta_team_invitations WHERE id=? AND email=? AND accepted_user_id IS NULL AND revoked_at IS NULL AND expires_at>?)";
const GUARD_INVITATION_OPEN: NativeManageReadStatement = NativeManageReadStatement {
    kind: ME_GD_INVITATION_OPEN,
    sql: SQL_GUARD_INVITATION_OPEN,
    bind_count: 3,
};

/// Native successor of the TypeScript Finance attachment version guard. The
/// caller binds `[target_id, company_id, version]`; the duplicated Company
/// predicate is retained byte for byte.
pub const ME_GD_COMPANY_PROVISIONING_VERSION: &str = "manage_guard_company_provisioning_version";
const SQL_GUARD_COMPANY_PROVISIONING_VERSION: &str = "EXISTS(SELECT 1 FROM company_provisioning WHERE company_id=? AND company_id=? AND version=?)";
const GUARD_COMPANY_PROVISIONING_VERSION: NativeManageReadStatement = NativeManageReadStatement {
    kind: ME_GD_COMPANY_PROVISIONING_VERSION,
    sql: SQL_GUARD_COMPANY_PROVISIONING_VERSION,
    bind_count: 3,
};

/// Native successor of the TypeScript `beta-team` member-capacity guard. The
/// caller binds `[company_id, company_id]`.
pub const ME_GD_BETA_MEMBER_CAPACITY: &str = "manage_guard_beta_member_capacity";
const SQL_GUARD_BETA_MEMBER_CAPACITY: &str = "(SELECT count(*) FROM beta_members m JOIN hr_people p ON p.user_id=m.user_id WHERE p.company_id=?)<(SELECT\tmember_limit FROM beta_policy WHERE company_id=?)";
const GUARD_BETA_MEMBER_CAPACITY: NativeManageReadStatement = NativeManageReadStatement {
    kind: ME_GD_BETA_MEMBER_CAPACITY,
    sql: SQL_GUARD_BETA_MEMBER_CAPACITY,
    bind_count: 2,
};

/// Native successor of the TypeScript `beta-team` branch-capacity guard. The
/// caller binds `[company_id, company_id]`.
pub const ME_GD_BETA_BRANCH_CAPACITY: &str = "manage_guard_beta_branch_capacity";
const SQL_GUARD_BETA_BRANCH_CAPACITY: &str = "(SELECT count(*) FROM organization_nodes WHERE kind='branch' AND company_id=?)<(SELECT\tbranch_limit FROM beta_policy WHERE company_id=?)";
const GUARD_BETA_BRANCH_CAPACITY: NativeManageReadStatement = NativeManageReadStatement {
    kind: ME_GD_BETA_BRANCH_CAPACITY,
    sql: SQL_GUARD_BETA_BRANCH_CAPACITY,
    bind_count: 2,
};

const STATEMENTS: &[NativeManageReadStatement] = &[
    GUARD_INVITATION_OPEN,
    GUARD_COMPANY_PROVISIONING_VERSION,
    GUARD_BETA_MEMBER_CAPACITY,
    GUARD_BETA_BRANCH_CAPACITY,
];

/// Resolve an allow-listed owner guard kind. Any unregistered kind fails closed.
pub fn guard_statement(kind: &str) -> Option<&'static NativeManageReadStatement> {
    STATEMENTS.iter().find(|statement| statement.kind == kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invitation_guard_renders_the_retired_predicate_byte_for_byte() {
        let statement = guard_statement(ME_GD_INVITATION_OPEN).expect("registered guard");
        assert_eq!(statement.kind, ME_GD_INVITATION_OPEN);
        assert_eq!(statement.sql, SQL_GUARD_INVITATION_OPEN);
        assert_eq!(statement.bind_count, 3);
        assert_eq!(statement.sql.matches('?').count(), 3);
        assert!(statement.sql.starts_with("EXISTS(SELECT 1 "));
        assert!(statement.sql.ends_with("expires_at>?)"));
    }

    #[test]
    fn capacity_and_provisioning_guards_render_the_retired_predicates() {
        for (kind, sql, binds) in [
            (
                ME_GD_COMPANY_PROVISIONING_VERSION,
                SQL_GUARD_COMPANY_PROVISIONING_VERSION,
                3,
            ),
            (
                ME_GD_BETA_MEMBER_CAPACITY,
                SQL_GUARD_BETA_MEMBER_CAPACITY,
                2,
            ),
            (
                ME_GD_BETA_BRANCH_CAPACITY,
                SQL_GUARD_BETA_BRANCH_CAPACITY,
                2,
            ),
        ] {
            let statement = guard_statement(kind).expect("registered capacity guard");
            assert_eq!(statement.kind, kind);
            assert_eq!(statement.sql, sql);
            assert_eq!(statement.bind_count, binds);
            assert_eq!(sql.matches('?').count(), binds);
        }
        assert_eq!(
            SQL_GUARD_COMPANY_PROVISIONING_VERSION,
            "EXISTS(SELECT 1 FROM company_provisioning WHERE company_id=? AND company_id=? AND version=?)"
        );
        assert!(SQL_GUARD_BETA_MEMBER_CAPACITY.contains("(SELECT\tmember_limit "));
        assert!(SQL_GUARD_BETA_BRANCH_CAPACITY.contains("(SELECT\tbranch_limit "));
    }

    #[test]
    fn unadmitted_guard_kinds_fail_closed() {
        for kind in [
            "manage_guard_invitation",
            "manage_guard_invitation_open_extra",
            "manage_guard_company_provisioning_version_extra",
            "manage_guard_beta_member_capacity_extra",
        ] {
            assert!(
                guard_statement(kind).is_none(),
                "{kind} must stay unregistered"
            );
        }
    }

    #[test]
    fn guards_are_predicates_without_locks_or_writes() {
        for statement in STATEMENTS {
            let sql = statement.sql.to_ascii_lowercase();
            assert!(
                sql.starts_with("exists(select ") || sql.starts_with("(select "),
                "{}",
                statement.kind
            );
            assert!(!sql.contains(';'));
            assert!(!sql.contains("lock table "));
            assert!(!sql.contains("for update"));
            assert!(!sql.contains("insert "));
            assert!(!sql.contains("update "));
            assert!(!sql.contains("delete "));
        }
    }
}

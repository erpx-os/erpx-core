//! Owner-owned caller-unit lock plans for Manage ERPX. The mounted
//! `/manage/lock-plan` route resolves an allow-listed kind here and returns the
//! exact statement for the caller to execute inside its own already-open
//! transaction. Locks acquire no additional transaction and carry no write
//! ledger; ordering stays with the caller's existing batch.

use crate::adapters::native_owner_read_sql::NativeManageReadStatement;

/// Native successor of the Identity Access `lockLegacyBetaAccess` fence.
pub const ME_LK_BETA_POLICY_SHARE: &str = "manage_lock_beta_policy_share";
const SQL_LOCK_BETA_POLICY_SHARE: &str = "LOCK TABLE beta_policy IN SHARE MODE";
const LOCK_BETA_POLICY_SHARE: NativeManageReadStatement = NativeManageReadStatement {
    kind: ME_LK_BETA_POLICY_SHARE,
    sql: SQL_LOCK_BETA_POLICY_SHARE,
    bind_count: 0,
};

/// Native successor of the Company provisioning attachment source lock.
pub const ME_LK_COMPANY_PROVISIONING_SHARE_ROW_EXCLUSIVE: &str =
    "manage_lock_company_provisioning_share_row_exclusive";
const SQL_LOCK_COMPANY_PROVISIONING_SHARE_ROW_EXCLUSIVE: &str =
    "LOCK TABLE company_provisioning,company_provisioning_events IN SHARE ROW EXCLUSIVE MODE";
const LOCK_COMPANY_PROVISIONING_SHARE_ROW_EXCLUSIVE: NativeManageReadStatement =
    NativeManageReadStatement {
        kind: ME_LK_COMPANY_PROVISIONING_SHARE_ROW_EXCLUSIVE,
        sql: SQL_LOCK_COMPANY_PROVISIONING_SHARE_ROW_EXCLUSIVE,
        bind_count: 0,
    };

const STATEMENTS: &[NativeManageReadStatement] = &[
    LOCK_BETA_POLICY_SHARE,
    LOCK_COMPANY_PROVISIONING_SHARE_ROW_EXCLUSIVE,
];

/// Resolve an allow-listed owner lock kind. Any unregistered kind fails closed.
pub fn lock_statement(kind: &str) -> Option<&'static NativeManageReadStatement> {
    STATEMENTS.iter().find(|statement| statement.kind == kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locks_render_the_retired_literals_byte_for_byte() {
        for (kind, sql) in [
            (ME_LK_BETA_POLICY_SHARE, SQL_LOCK_BETA_POLICY_SHARE),
            (
                ME_LK_COMPANY_PROVISIONING_SHARE_ROW_EXCLUSIVE,
                SQL_LOCK_COMPANY_PROVISIONING_SHARE_ROW_EXCLUSIVE,
            ),
        ] {
            let statement = lock_statement(kind).expect("registered owner lock");
            assert_eq!(statement.kind, kind);
            assert_eq!(statement.sql, sql);
            assert_eq!(statement.bind_count, 0);
            assert!(sql.starts_with("LOCK TABLE "));
            assert_eq!(sql.matches('?').count(), 0);
        }
    }

    #[test]
    fn unadmitted_lock_kinds_fail_closed() {
        for kind in [
            "manage_lock_beta_policy_exclusive",
            "manage_lock_beta_policy_share_extra",
            "manage_lock_company_provisioning",
        ] {
            assert!(lock_statement(kind).is_none(), "{kind} must stay unregistered");
        }
    }

    #[test]
    fn locks_are_lock_only_without_reads_or_writes() {
        for statement in STATEMENTS {
            let sql = statement.sql.to_ascii_uppercase();
            assert!(sql.starts_with("LOCK TABLE "));
            assert!(!sql.contains(';'));
            assert!(!sql.contains("SELECT "));
            assert!(!sql.contains("INSERT "));
            assert!(!sql.contains("UPDATE "));
            assert!(!sql.contains("DELETE "));
        }
    }
    #[test]
    fn public_accessor_matches_internal_registry_for_beta_policy_share() {
        use crate::public::{owner_lock_statement, ME_LK_BETA_POLICY_SHARE as PUBLIC_KIND};
        assert_eq!(PUBLIC_KIND, ME_LK_BETA_POLICY_SHARE);
        assert_eq!(PUBLIC_KIND, "manage_lock_beta_policy_share");
        let internal = lock_statement(ME_LK_BETA_POLICY_SHARE).expect("internal beta policy share lock");
        let planned = owner_lock_statement(PUBLIC_KIND).expect("public beta policy share lock plan");
        assert_eq!(planned.kind, internal.kind);
        assert_eq!(planned.sql, internal.sql);
        assert_eq!(planned.sql, "LOCK TABLE beta_policy IN SHARE MODE");
        assert_eq!(planned.bind_count, internal.bind_count);
        assert_eq!(planned.bind_count, 0);
    }

}

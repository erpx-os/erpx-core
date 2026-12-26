pub use crate::adapters::native_benefit_lock_sql::{
    LK_PACKAGE_OBLIGATIONS_SHARE, LK_PEOPLE_PACKAGE_OBLIGATIONS_SHARE,
    LK_SOURCE_READ_SHARE_ROW_EXCLUSIVE, LOCKS, NativeBenefitLockStatement, lock_statement,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_lock_registry_resolves_every_registered_kind() {
        assert_eq!(LOCKS.len(), 3);
        for entry in LOCKS {
            let resolved = lock_statement(entry.kind).expect("registered lock kind");
            assert_eq!(resolved.kind, entry.kind);
            assert_eq!(resolved.sql, entry.sql);
            assert_eq!(resolved.bind_count, 0);
            assert!(resolved.sql.starts_with("LOCK TABLE "));
        }
        assert!(lock_statement(LK_PACKAGE_OBLIGATIONS_SHARE).is_some());
        assert!(lock_statement(LK_PEOPLE_PACKAGE_OBLIGATIONS_SHARE).is_some());
        assert!(lock_statement(LK_SOURCE_READ_SHARE_ROW_EXCLUSIVE).is_some());
    }

    #[test]
    fn public_lock_registry_fails_closed_on_unknown_kinds() {
        assert!(lock_statement("benefits_lk_unknown").is_none());
        assert!(lock_statement("benefits_rd_package_obligation_facts").is_none());
        assert!(lock_statement("").is_none());
    }
}

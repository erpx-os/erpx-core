//! Public surface for the native Benefits owner read plans.
pub use crate::adapters::native_owner_read_sql::{
    NativeBenefitEngStatement, NativeBenefitReadStatement, WRITE_ATTACHMENT_VERSION_STEP_DEPENDENT,
    WRITE_ATTACHMENT_VERSION_STEP_ELECTION, WRITE_ATTACHMENT_VERSION_STEP_PLAN, eng_statement,
    is_eng, plan_eng_statement, read_statement, write_statement, RD_NATIVE_SOURCE_PROBE,
};
pub use serde_json::Value;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_write_registry_resolves_every_version_step_kind() {
        for (kind, table) in [
            (WRITE_ATTACHMENT_VERSION_STEP_PLAN, "benefit_plans"),
            (WRITE_ATTACHMENT_VERSION_STEP_DEPENDENT, "benefit_dependents"),
            (WRITE_ATTACHMENT_VERSION_STEP_ELECTION, "benefit_elections"),
        ] {
            let statement = write_statement(kind).expect("registered write kind");
            assert_eq!(statement.kind, kind);
            assert_eq!(statement.bind_count, 3);
            assert!(statement.sql.starts_with(&format!("UPDATE {table} SET version=version+1")));
            assert!(read_statement(kind).is_none());
        }
    }

    #[test]
    fn public_registries_fail_closed_on_unknown_kinds() {
        assert!(write_statement("benefits_write_unknown").is_none());
        assert!(write_statement("").is_none());
        assert!(eng_statement("benefits_rd_unknown").is_none());
        assert!(!is_eng("benefits_rd_unknown"));
    }
}

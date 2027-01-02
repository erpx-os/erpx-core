//! Owner-owned caller-unit lock plans for Benefits.
//!
//! Closed kinds select one fixed `LOCK TABLE` statement. The caller prepares
//! and batches it on its own already-open unit, so transaction scope and lock
//! order are unchanged. No SQL is accepted from the wire and no TypeScript SQL
//! mirror remains for these locks.

/// One fixed owner lock and its positional bind count.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeBenefitLockStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
}

/// Benefits package-obligation sources, including the command ledger.
pub const LK_PACKAGE_OBLIGATIONS_SHARE: &str = "benefits_lk_package_obligations_share";
/// People Benefits package-obligation sources.
pub const LK_PEOPLE_PACKAGE_OBLIGATIONS_SHARE: &str =
    "benefits_lk_people_package_obligations_share";
/// Benefits attachment/source read lease.
pub const LK_SOURCE_READ_SHARE_ROW_EXCLUSIVE: &str = "benefits_lk_source_read_share_row_exclusive";

pub const LOCKS: &[NativeBenefitLockStatement] = &[
    NativeBenefitLockStatement {
        kind: LK_PACKAGE_OBLIGATIONS_SHARE,
        sql: "LOCK TABLE benefit_plans,benefit_plan_events,benefit_enrollment_windows,benefit_window_events,benefit_dependents,benefit_dependent_events,benefit_elections,benefit_election_events,benefit_payroll_inputs,command_receipts IN SHARE MODE",
        bind_count: 0,
    },
    NativeBenefitLockStatement {
        kind: LK_PEOPLE_PACKAGE_OBLIGATIONS_SHARE,
        sql: "LOCK TABLE benefit_plans,benefit_plan_events,benefit_dependents,benefit_dependent_events,benefit_enrollment_windows,benefit_window_events,benefit_elections,benefit_election_events,benefit_payroll_inputs IN SHARE MODE",
        bind_count: 0,
    },
    NativeBenefitLockStatement {
        kind: LK_SOURCE_READ_SHARE_ROW_EXCLUSIVE,
        sql: "LOCK TABLE benefit_plans,benefit_plan_events,benefit_enrollment_windows,benefit_window_events,benefit_dependents,benefit_dependent_events,benefit_elections,benefit_election_events,benefit_payroll_inputs IN SHARE ROW EXCLUSIVE MODE",
        bind_count: 0,
    },
];

/// Resolve an allow-listed owner lock kind. Unknown kinds fail closed.
pub fn lock_statement(kind: &str) -> Option<&'static NativeBenefitLockStatement> {
    LOCKS.iter().find(|statement| statement.kind == kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_registry_matches_the_owner_contract() {
        let contract: std::collections::BTreeMap<String, String> =
            serde_json::from_str(include_str!("../adapters/benefits-lock-plans.json"))
                .expect("benefits lock contract");
        assert_eq!(contract.len(), LOCKS.len());
        for entry in LOCKS {
            assert_eq!(
                contract.get(entry.kind).map(String::as_str),
                Some(entry.sql),
                "{}",
                entry.kind
            );
            assert!(entry.sql.starts_with("LOCK TABLE "));
            assert!(!entry.sql.contains(';'));
            assert_eq!(entry.sql.matches('?').count(), entry.bind_count);
        }
    }

    #[test]
    fn unknown_kinds_fail_closed() {
        for kind in [
            "benefits_lk_unknown",
            "benefits_rd_package_obligation_facts",
            "benefits_lk_package_obligations_share_extra",
        ] {
            assert!(lock_statement(kind).is_none(), "{kind}");
        }
    }
}

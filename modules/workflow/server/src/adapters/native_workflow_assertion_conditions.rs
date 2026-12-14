//! Native-owned Workflow fixed assertion-condition SQL.
//!
//! The retired Workflow TypeScript guard built its `override-independent`
//! assertion condition from a fixed template; the condition is owner SQL, not
//! caller input. Its exact bytes now live as
//! [`OVERRIDE_INDEPENDENT_CONDITION`] in the wave3 planner registry
//! (`domain/workflow_wave3.rs`), which substitutes its own copy for the
//! closed override-independent assertion kind; this twin only re-exports the
//! const beside its byte oracle and keeps the keyed accessor the decision
//! guards consume. No TypeScript SQL template remains for this condition.
#![allow(dead_code)]

pub use crate::domain::workflow_wave3::OVERRIDE_INDEPENDENT_CONDITION;

/// One fixed condition, or `None` for an unknown key. The key is a closed
/// discriminator, never caller-supplied SQL.
pub fn assertion_condition(key: &str) -> Option<&'static str> {
    match key {
        "overrideIndependent" => Some(OVERRIDE_INDEPENDENT_CONDITION),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn digest(value: &str) -> String {
        format!("{:x}", Sha256::digest(value.as_bytes()))
    }

    /// Byte oracle captured from the retired TypeScript guard template before
    /// the native assertion-condition contract moved it into this owner file.
    #[test]
    fn contract_is_byte_exact_to_the_retired_typescript_tokens() {
        let sql = assertion_condition("overrideIndependent")
            .expect("override-independent condition must exist");
        assert_eq!(sql.len(), 234, "overrideIndependent length");
        assert_eq!(
            digest(sql),
            "fff7b1f0a451b59c51edf63cac7f2aaab30b05d7536d803aa455f7146828a3d0",
            "overrideIndependent digest"
        );
        assert_eq!(sql.matches('?').count(), 11, "overrideIndependent binds");
        assert!(assertion_condition("unknown").is_none());
    }

    /// The condition stays embeddable in the wave3 `CASE WHEN` template: no
    /// separator or comment tokens, no statement verbs, and the closed
    /// same-person/approved-step predicates the guard was retired with.
    #[test]
    fn contract_is_embeddable_and_carries_no_statement_shape() {
        let sql = OVERRIDE_INDEPENDENT_CONDITION;
        for forbidden in [
            ";",
            "--",
            "/*",
            "*/",
            "INSERT INTO",
            "DELETE FROM",
            "UPDATE ",
            "LOCK TABLE",
        ] {
            assert!(
                !sql.contains(forbidden),
                "overrideIndependent contains {forbidden}"
            );
        }
        assert!(
            sql.len() <= 32768,
            "overrideIndependent exceeds the planner bound"
        );
        assert!(sql.starts_with("NOT iam_same_person(?, ?, ?) AND "));
        assert!(sql.contains("(?::text IS NULL OR NOT iam_same_person(?, ?, ?))"));
        assert!(sql.contains(
            "NOT EXISTS(SELECT 1 FROM approval_steps s WHERE s.instance_id=? AND s.ordinal<?"
        ));
        assert!(sql.ends_with("AND iam_same_person(s.approver_user_id,?,?))"));
    }
}

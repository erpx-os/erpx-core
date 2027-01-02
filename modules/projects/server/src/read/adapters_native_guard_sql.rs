//! Owner-owned caller-unit command-assertion conditions for Projects.
//!
//! A guard is a fixed boolean SELECT condition, never a business write. The
//! axum `command-plan` route returns the condition for the caller to hand to
//! the unchanged Workflow assertion path on its already-open unit. No SQL is
//! accepted from the wire.

/// A fixed assertion condition and its exact positional bind count.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeGuardStatement {
    pub kind: &'static str,
    pub condition: &'static str,
    pub bind_count: usize,
}

pub const GUARD_ATTACHMENT_PROJECT_VERSION: &str = "projects_guard_attachment_project_version";
pub const GUARD_MEMBER_SCOPE: &str = "projects_guard_member_scope";

const GUARDS: &[NativeGuardStatement] = &[
    NativeGuardStatement {
        kind: GUARD_ATTACHMENT_PROJECT_VERSION,
        condition: "EXISTS(SELECT 1 FROM staff_projects WHERE id=? AND company_id=? AND version=?)",
        bind_count: 3,
    },
    NativeGuardStatement {
        kind: GUARD_MEMBER_SCOPE,
        condition: "EXISTS(SELECT 1 FROM staff_projects p WHERE p.id=? AND p.company_id=? AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?)))",
        bind_count: 4,
    },
];

/// Resolve an owner guard condition. `None` for every unregistered
/// discriminator; guards are never reported as reads.
pub fn guard_statement(kind: &str) -> Option<&'static NativeGuardStatement> {
    GUARDS.iter().find(|guard| guard.kind == kind)
}

/// Whether a discriminator is an owner guard kind (never a read or write kind).
pub fn is_guard(kind: &str) -> bool {
    guard_statement(kind).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guards_are_bounded_select_conditions_only() {
        assert_eq!(GUARDS.len(), 2);
        for guard in GUARDS {
            let upper = guard.condition.to_ascii_uppercase();
            assert!(upper.contains("SELECT"), "{}", guard.kind);
            assert!(!upper.contains("INSERT"), "{}", guard.kind);
            assert!(!upper.contains(" UPDATE "), "{}", guard.kind);
            assert!(!upper.contains("DELETE"), "{}", guard.kind);
            assert!(!upper.contains("FOR UPDATE"), "{}", guard.kind);
            assert!(!upper.contains("FOR SHARE"), "{}", guard.kind);
            assert!(!upper.contains("LOCK TABLE"), "{}", guard.kind);
            assert_eq!(
                guard.condition.matches('?').count(),
                guard.bind_count,
                "{}",
                guard.kind
            );
            assert_eq!(
                guard_statement(guard.kind).map(|item| item.kind),
                Some(guard.kind)
            );
        }
        assert!(is_guard(GUARD_ATTACHMENT_PROJECT_VERSION));
        assert!(is_guard(GUARD_MEMBER_SCOPE));
        assert!(!is_guard("projects_rd_task_image"));
        assert!(guard_statement("projects_guard_unknown").is_none());
    }

    #[test]
    fn retired_guard_condition_matches_literal_and_binds() {
        let guard = guard_statement(GUARD_ATTACHMENT_PROJECT_VERSION).expect("guard kind");
        assert_eq!(
            guard.condition,
            "EXISTS(SELECT 1 FROM staff_projects WHERE id=? AND company_id=? AND version=?)"
        );
        assert_eq!(guard.bind_count, 3);
    }

    #[test]
    fn member_scope_guard_condition_matches_literal_and_binds() {
        let guard = guard_statement(GUARD_MEMBER_SCOPE).expect("guard kind");
        assert_eq!(
            guard.condition,
            "EXISTS(SELECT 1 FROM staff_projects p WHERE p.id=? AND p.company_id=? AND (p.owner_user_id=? OR EXISTS(SELECT 1 FROM staff_project_members m WHERE m.project_id=p.id AND m.user_id=?)))"
        );
        assert_eq!(guard.bind_count, 4);
    }
}

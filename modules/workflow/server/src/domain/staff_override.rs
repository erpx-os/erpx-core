//! Pure facts for the staff-step superior-override predicate
//! (`canOverrideStaffStep`, `application/approvals.ts`).
//!
//! The database-bound halves (active roster, appointed authority,
//! scoped role) live in `adapters::staff_override`; this module owns
//! the transport shapes both sides exchange and the pure
//! level/independence derivatives, byte-exact with the retained
//! `canOverrideStaffStep` order:
//! 1. assigned and reviewer are both exactly-one active staff rows
//!    with truthy `level_number` (JS truthiness: missing/`0` falsy),
//!    and the reviewer's level is strictly superior
//!    (`reviewer.level_number < assigned.level_number`);
//! 2. neither the requester nor the preparer is the reviewer
//!    (same `person_id` under either user id).
//!
//! The reporting-chain membership check stays in
//! [`super::flow_resolution::reporting_chain`].

/// Retained override context, field-for-field the TS
/// `canOverrideStaffStep` context (composition maps the Records
/// `StaffStepOverrideContext` 1:1 onto this transport).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StaffStepOverrideContext {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub requester_user_id: String,
    pub preparer_user_id: Option<String>,
    pub assigned_user_id: String,
}

/// Retained override actor projection (`Pick<StaffActor, ...>`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StaffStepOverrideActor {
    pub company_id: String,
    pub user_id: String,
    pub role: String,
    pub assignment_id: String,
}

/// One active-roster person fact: the columns the retained
/// predicate reads (`person_id`, `user_id`,
/// `manager_person_id`, `level_number`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StaffOverridePersonFact {
    pub person_id: String,
    pub user_id: String,
    pub manager_person_id: Option<String>,
    pub level_number: Option<i64>,
}

/// Retained level gate: both levels truthy (present and non-zero)
/// and the reviewer strictly senior
/// (`reviewer.level_number < assigned.level_number`).
pub fn superior_by_level(assigned_level: Option<i64>, reviewer_level: Option<i64>) -> bool {
    match (assigned_level, reviewer_level) {
        (Some(assigned), Some(reviewer)) => assigned != 0 && reviewer != 0 && reviewer < assigned,
        _ => false,
    }
}

pub fn same_company(context: &StaffStepOverrideContext, actor: &StaffStepOverrideActor) -> bool {
    !context.company_id.is_empty() && context.company_id == actor.company_id
}

pub fn scope_matches(
    scope_kind: &str,
    scope_node_id: Option<&str>,
    context: &StaffStepOverrideContext,
) -> bool {
    match scope_kind {
        "holding" => true,
        "branch" => scope_node_id.is_some() && scope_node_id == context.branch_id.as_deref(),
        "department" => {
            scope_node_id.is_some() && scope_node_id == context.department_id.as_deref()
        }
        _ => false,
    }
}

/// Retained independence refusal: requester or preparer (truthy ids
/// only) resolves to the reviewer's person.
pub fn independent_of_request(
    people: &[StaffOverridePersonFact],
    reviewer_person_id: &str,
    requester_user_id: &str,
    preparer_user_id: Option<&str>,
) -> bool {
    let same_person = |user_id: &str| {
        people
            .iter()
            .any(|person| person.user_id == user_id && person.person_id == reviewer_person_id)
    };
    !((!requester_user_id.is_empty() && same_person(requester_user_id))
        || preparer_user_id.is_some_and(|preparer| !preparer.is_empty() && same_person(preparer)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(company: &str) -> StaffStepOverrideContext {
        StaffStepOverrideContext {
            company_id: company.into(),
            branch_id: Some("branch-1".into()),
            department_id: Some("dept-1".into()),
            requester_user_id: "requester-1".into(),
            preparer_user_id: None,
            assigned_user_id: "assigned-1".into(),
        }
    }

    fn act(company: &str) -> StaffStepOverrideActor {
        StaffStepOverrideActor {
            company_id: company.into(),
            user_id: "reviewer-1".into(),
            role: "manager".into(),
            assignment_id: "a-1".into(),
        }
    }

    fn person(user: &str, person_id: &str, level: Option<i64>) -> StaffOverridePersonFact {
        StaffOverridePersonFact {
            person_id: person_id.into(),
            user_id: user.into(),
            manager_person_id: None,
            level_number: level,
        }
    }

    #[test]
    fn superior_by_level_mirrors_js_truthiness_and_order() {
        assert!(superior_by_level(Some(3), Some(1)));
        assert!(!superior_by_level(Some(1), Some(3)));
        assert!(!superior_by_level(Some(2), Some(2)));
        assert!(!superior_by_level(Some(0), Some(1)), "zero level is falsy");
        assert!(!superior_by_level(Some(3), Some(0)));
        assert!(!superior_by_level(None, Some(1)));
        assert!(!superior_by_level(Some(3), None));
    }

    #[test]
    fn mismatched_company_or_branch_scope_is_rejected() {
        assert!(same_company(&ctx("company-1"), &act("company-1")));
        assert!(!same_company(&ctx("company-1"), &act("company-2")));
        assert!(!same_company(&ctx(""), &act("")));
        let context = ctx("company-1");
        assert!(scope_matches("holding", None, &context));
        assert!(scope_matches("branch", Some("branch-1"), &context));
        assert!(!scope_matches("branch", Some("branch-2"), &context));
        assert!(!scope_matches("branch", None, &context));
        assert!(scope_matches("department", Some("dept-1"), &context));
        assert!(!scope_matches("department", Some("dept-2"), &context));
        assert!(!scope_matches("department", None, &context));
        assert!(!scope_matches("unknown", Some("branch-1"), &context));
    }

    #[test]
    fn independence_checks_requester_and_preparer_persons() {
        let people = vec![
            person("requester-1", "p-reviewer", Some(1)),
            person("creator-1", "p-other", Some(2)),
        ];
        assert!(!independent_of_request(
            &people,
            "p-reviewer",
            "requester-1",
            Some("creator-1")
        ));
        assert!(independent_of_request(
            &people,
            "p-reviewer",
            "someone-else",
            Some("creator-1")
        ));
        assert!(independent_of_request(&people, "p-reviewer", "", None));
    }
}

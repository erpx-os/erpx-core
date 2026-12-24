//! Pure journal reviewer selection; owner-sourced participants and current work
//! authority must be supplied by the same transaction's composition.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JournalFlowCandidate {
    pub user_id: String,
    pub name: String,
    pub team_name: String,
}

/// The saved route takes precedence over defaults, and an ineligible named
/// primary never falls through to another reviewer. Only a single candidate is
/// selected automatically when neither route nor default names a primary.
pub fn select_journal_primary<'a>(
    candidates: &'a [JournalFlowCandidate],
    saved: Option<&str>,
    default: Option<&str>,
    actor: &str,
    actor_can_participate: bool,
) -> Result<&'a JournalFlowCandidate, BusinessError> {
    let selected = saved
        .or(default)
        .or_else(|| (candidates.len() == 1).then(|| candidates[0].user_id.as_str()));
    let primary =
        selected.and_then(|id| candidates.iter().find(|candidate| candidate.user_id == id));
    let Some(primary) = primary else {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "FLOW_PRIMARY_REQUIRED",
            "An eligible primary reviewer is required.",
        ));
    };
    if primary.user_id != actor || !actor_can_participate {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "FLOW_PRIMARY_REQUIRED",
            "This action belongs to the current primary reviewer.",
        ));
    }
    Ok(primary)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand(user_id: &str) -> JournalFlowCandidate {
        JournalFlowCandidate {
            user_id: user_id.to_owned(),
            name: user_id.to_owned(),
            team_name: "Finance".to_owned(),
        }
    }

    #[test]
    fn ineligible_saved_primary_never_falls_through_to_sole_candidate() {
        let candidates = [cand("user-b")];
        let error = select_journal_primary(&candidates, Some("user-a"), None, "user-b", true)
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "FLOW_PRIMARY_REQUIRED");
    }

    #[test]
    fn ineligible_default_primary_never_falls_through_to_sole_candidate() {
        let candidates = [cand("user-b")];
        let error = select_journal_primary(&candidates, None, Some("user-a"), "user-b", true)
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "FLOW_PRIMARY_REQUIRED");
    }

    #[test]
    fn saved_primary_takes_precedence_over_default() {
        let candidates = [cand("user-a"), cand("user-b")];
        let primary = select_journal_primary(
            &candidates,
            Some("user-a"),
            Some("user-b"),
            "user-a",
            true,
        )
        .unwrap();
        assert_eq!(primary.user_id, "user-a");
    }

    #[test]
    fn sole_candidate_auto_selected_only_when_unnamed() {
        let candidates = [cand("user-a")];
        let primary =
            select_journal_primary(&candidates, None, None, "user-a", true).unwrap();
        assert_eq!(primary.user_id, "user-a");
    }

    #[test]
    fn multiple_candidates_without_selection_conflict() {
        let candidates = [cand("user-a"), cand("user-b")];
        let error =
            select_journal_primary(&candidates, None, None, "user-a", true).unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "FLOW_PRIMARY_REQUIRED");
    }

    #[test]
    fn actor_mismatch_is_forbidden() {
        let candidates = [cand("user-a"), cand("user-b")];
        let error = select_journal_primary(&candidates, Some("user-a"), None, "user-b", true)
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "FLOW_PRIMARY_REQUIRED");
    }

    #[test]
    fn actor_without_participation_is_forbidden() {
        let candidates = [cand("user-a")];
        let error = select_journal_primary(&candidates, Some("user-a"), None, "user-a", false)
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "FLOW_PRIMARY_REQUIRED");
    }

    #[test]
    fn no_candidates_conflict() {
        let error = select_journal_primary(&[], None, None, "user-a", true).unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "FLOW_PRIMARY_REQUIRED");
    }
}

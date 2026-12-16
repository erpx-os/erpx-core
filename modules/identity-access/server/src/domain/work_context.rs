//! Current selected grant facts, not a permission-bearing actor or an owner authorization token.
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, FailureKind, HoldingId, RecordId, UserId,
};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkScopeKind {
    Holding,
    Branch,
    Department,
}
impl WorkScopeKind {
    /// Retained wire spelling (`assignmentScope` / `scopeKind`):
    /// `holding` / `branch` / `department`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Holding => "holding",
            Self::Branch => "branch",
            Self::Department => "department",
        }
    }
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "holding" => Some(Self::Holding),
            "branch" => Some(Self::Branch),
            "department" => Some(Self::Department),
            _ => None,
        }
    }
}

/// Fresh-MFA window (epoch millis): TS `requireFreshMfa` cutoff
/// `now - 300000` (`application/mfa.ts`), the Control `pc_fresh_mfa`
/// probe condition (`verified_at > cutoff`).
pub const FRESH_MFA_WINDOW_MS: i64 = 300_000;

/// Control-probe cutoff for `pc_fresh_mfa` binds `(user, session, cutoff, iso_now)`.
pub fn fresh_mfa_cutoff(now: i64) -> i64 {
    now - FRESH_MFA_WINDOW_MS
}

/// D1-B authoritative freshness horizon from a Control `pc_fresh_mfa`
/// hit: `now + window`, capped at the authority expiry. A miss is
/// never fresh, whatever directory-sync horizon the caller holds —
/// the probe supersedes `command_iam_metadata().fresh_until`
/// (directory-sync freshness only) for evidence binds.
pub fn probe_fresh_until(probe_hit: bool, now: i64, expires_at: i64) -> Option<i64> {
    if probe_hit && expires_at > now {
        Some(now.saturating_add(FRESH_MFA_WINDOW_MS).min(expires_at))
    } else {
        None
    }
}
#[derive(Clone, Debug)]
pub struct ExpectedWorkSelection {
    pub revision: i64,
    pub assignment_id: AssignmentId,
    pub assignment_version: i64,
}
/// Adapter input only. Session facts must come from the retained Control verification lease.
#[derive(Clone, Debug)]
pub struct WorkContextRequest {
    pub holding_id: HoldingId,
    pub company_id: CompanyId,
    pub branch_slug: Option<String>,
    pub department_slug: Option<String>,
    pub session_id: RecordId,
    pub user_id: UserId,
    pub session_expires_at: i64,
    pub expected: Option<ExpectedWorkSelection>,
    pub mutation: bool,
}
#[derive(Clone, Debug)]
pub struct WorkspaceLineageFact {
    pub company_id: CompanyId,
    pub branch_id: Option<RecordId>,
    pub department_id: Option<RecordId>,
    pub branch_slug: Option<String>,
    pub department_slug: Option<String>,
}
#[derive(Clone, Debug)]
pub struct WorkAssignmentFact {
    pub id: AssignmentId,
    pub user_id: UserId,
    pub company_id: CompanyId,
    pub role: String,
    pub modules: Vec<String>,
    pub scope_kind: WorkScopeKind,
    pub scope_node_id: Option<RecordId>,
    pub version: i64,
    pub valid_from: i64,
    pub valid_until: i64,
    pub revoked: bool,
}
#[derive(Clone, Debug)]
pub struct PublishedRoleFact {
    pub id: String,
    pub company_id: String,
    pub revision: i64,
    pub active: bool,
    pub scopes: Vec<WorkScopeKind>,
}
#[derive(Clone, Debug)]
pub struct ActiveSelectionFact {
    pub session_id: RecordId,
    pub user_id: UserId,
    pub company_id: CompanyId,
    pub assignment_id: Option<AssignmentId>,
    pub assignment_version: Option<i64>,
    pub revision: i64,
    pub expires_at: i64,
}
#[derive(Clone, Debug)]
pub struct WorkContextSnapshot {
    pub workspace: Option<WorkspaceLineageFact>,
    pub selection: Option<ActiveSelectionFact>,
    pub assignment: Option<WorkAssignmentFact>,
    pub role: Option<PublishedRoleFact>,
    pub session_revoked: bool,
    pub directory_stale: bool,
    pub principal_active: bool,
    pub assignment_active: bool,
}
/// A caller still needs current effective IAM permission and the owner's record policy.
#[derive(Clone, Debug)]
pub struct CurrentWorkSelection {
    pub(crate) workspace: WorkspaceLineageFact,
    pub(crate) assignment: WorkAssignmentFact,
    pub(crate) revision: i64,
    pub(crate) role_revision: i64,
    pub(crate) expires_at: i64,
}
impl CurrentWorkSelection {
    pub fn workspace(&self) -> &WorkspaceLineageFact {
        &self.workspace
    }
    pub fn assignment(&self) -> &WorkAssignmentFact {
        &self.assignment
    }
    pub fn revision(&self) -> i64 {
        self.revision
    }
    pub fn role_revision(&self) -> i64 {
        self.role_revision
    }
    pub fn expires_at(&self) -> i64 {
        self.expires_at
    }
}
pub fn context_error(code: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        code,
        "Your selected work context changed. Review the current workspace and role.",
    )
}
pub fn assignment_applies(
    assignment: &WorkAssignmentFact,
    workspace: &WorkspaceLineageFact,
) -> bool {
    assignment.company_id == workspace.company_id
        && match assignment.scope_kind {
            WorkScopeKind::Holding => true,
            WorkScopeKind::Branch => {
                assignment.scope_node_id.is_some()
                    && assignment.scope_node_id == workspace.branch_id
            }
            WorkScopeKind::Department => {
                assignment.scope_node_id.is_some()
                    && assignment.scope_node_id == workspace.department_id
            }
        }
}

/// Host and session identity are supplied by trusted adapters, never this route input.
#[derive(Clone, Debug)]
pub struct HoldingWorkspaceRequest {
    pub company_id: CompanyId,
    pub branch_slug: Option<String>,
    pub department_slug: Option<String>,
    pub expected: Option<ExpectedWorkSelection>,
    pub mutation: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_kind_wire_spellings_round_trip() {
        for (kind, wire) in [
            (WorkScopeKind::Holding, "holding"),
            (WorkScopeKind::Branch, "branch"),
            (WorkScopeKind::Department, "department"),
        ] {
            assert_eq!(kind.as_str(), wire);
            assert_eq!(WorkScopeKind::parse(wire), Some(kind));
        }
        assert_eq!(WorkScopeKind::parse("platform"), None);
        assert_eq!(WorkScopeKind::parse(""), None);
    }

    #[test]
    fn fresh_mfa_cutoff_is_now_minus_the_ts_window() {
        assert_eq!(FRESH_MFA_WINDOW_MS, 300_000);
        assert_eq!(fresh_mfa_cutoff(1_700_000_100_000), 1_699_999_800_000);
    }

    #[test]
    fn probe_hit_mints_a_capped_horizon_and_miss_never_does() {
        let now = 1_700_000_100_000;
        assert_eq!(
            probe_fresh_until(true, now, now + 3_600_000),
            Some(now + 300_000)
        );
        // Capped at the authority expiry, never beyond it.
        assert_eq!(
            probe_fresh_until(true, now, now + 60_000),
            Some(now + 60_000)
        );
        // D1 divergent cases: the directory horizon is not consulted.
        assert_eq!(probe_fresh_until(false, now, now + 3_600_000), None);
        assert_eq!(probe_fresh_until(true, now, now), None);
        assert_eq!(probe_fresh_until(true, now, now - 1), None);
    }

    fn assignment(
        scope_kind: WorkScopeKind,
        scope_node_id: Option<&str>,
        company_id: &str,
    ) -> WorkAssignmentFact {
        WorkAssignmentFact {
            id: AssignmentId::new("grant").unwrap(),
            user_id: UserId::new("user").unwrap(),
            company_id: CompanyId::new(company_id).unwrap(),
            role: "finance_preparer".into(),
            modules: vec!["finance".into()],
            scope_kind,
            scope_node_id: scope_node_id.map(|id| RecordId::new(id).unwrap()),
            version: 3,
            valid_from: 0,
            valid_until: 2_000,
            revoked: false,
        }
    }

    fn workspace(
        company_id: &str,
        branch_id: Option<&str>,
        department_id: Option<&str>,
    ) -> WorkspaceLineageFact {
        WorkspaceLineageFact {
            company_id: CompanyId::new(company_id).unwrap(),
            branch_id: branch_id.map(|id| RecordId::new(id).unwrap()),
            department_id: department_id.map(|id| RecordId::new(id).unwrap()),
            branch_slug: None,
            department_slug: None,
        }
    }

    #[test]
    fn branch_assignment_applies_only_to_its_branch_in_its_company() {
        let lineage = workspace("company", Some("branch"), Some("department"));
        assert!(assignment_applies(
            &assignment(WorkScopeKind::Branch, Some("branch"), "company"),
            &lineage
        ));
        assert!(!assignment_applies(
            &assignment(WorkScopeKind::Branch, Some("other-branch"), "company"),
            &lineage
        ));
        assert!(!assignment_applies(
            &assignment(WorkScopeKind::Branch, None, "company"),
            &lineage
        ));
        assert!(!assignment_applies(
            &assignment(WorkScopeKind::Branch, Some("branch"), "foreign"),
            &lineage
        ));
        assert!(!assignment_applies(
            &assignment(WorkScopeKind::Branch, Some("branch"), "company"),
            &workspace("company", None, None)
        ));
    }

    #[test]
    fn holding_assignment_applies_across_the_organization() {
        let branch_workspace = workspace("company", Some("branch"), Some("department"));
        let company_workspace = workspace("company", None, None);
        let holding = assignment(WorkScopeKind::Holding, None, "company");
        assert!(assignment_applies(&holding, &branch_workspace));
        assert!(assignment_applies(&holding, &company_workspace));
        assert!(assignment_applies(
            &assignment(WorkScopeKind::Holding, Some("branch"), "company"),
            &branch_workspace
        ));
        assert!(!assignment_applies(
            &assignment(WorkScopeKind::Holding, None, "foreign"),
            &branch_workspace
        ));
    }

    #[test]
    fn department_assignment_applies_only_to_its_department() {
        let lineage = workspace("company", Some("branch"), Some("department"));
        assert!(assignment_applies(
            &assignment(WorkScopeKind::Department, Some("department"), "company"),
            &lineage
        ));
        assert!(!assignment_applies(
            &assignment(
                WorkScopeKind::Department,
                Some("other-department"),
                "company"
            ),
            &lineage
        ));
        assert!(!assignment_applies(
            &assignment(WorkScopeKind::Department, None, "company"),
            &lineage
        ));
    }
}

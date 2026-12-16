//! Pure rules for the native explorer-detail read, mirroring the retained
//! Next route zod bounds, `peopleExplorerTabs`
//! (`domain/people-explorer-detail.ts`) and the Holding directory scope
//! asserts (`organization-server/domain/holding-directory.ts`). SQL lives
//! in the adapters module; cross-owner branches stay composition ports.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// One exact registered Holding target. `binding_id` is the holding
/// registration id resolved by slug (`holdingBindingBySlug`), carried by
/// composition configuration, never by a caller header.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PeopleExplorerTarget {
    pub host: String,
    pub holding_slug: String,
    pub binding_id: String,
}

/// Verified work context for one explorer-detail request. Identity and
/// permission fields arrive as gateway context headers; the scope fields
/// mirror `WorkContext.scope`/`assignmentScope` and are resolved from the
/// verified assignment by composition (see the lane report).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PeopleExplorerActor {
    pub holding_id: String,
    pub scope_holding_id: Option<String>,
    pub scope_company_id: Option<String>,
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub role: Option<String>,
    pub assignment_scope: Option<String>,
    pub permissions: Vec<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

impl PeopleExplorerActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|p| p == permission)
    }
    pub fn can_manage(&self) -> bool {
        self.has("people.manage")
    }
    pub fn can_read_pay(&self) -> bool {
        self.has("people.compensation.read") || self.has("people.compensation.payroll")
    }
    /// Retained `actor.scope.kind` (branding storefront gate).
    pub fn scope_kind(&self) -> Option<&str> {
        self.assignment_scope.as_deref()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PeopleExplorerKind {
    Company,
    Branch,
    Department,
    Team,
    Position,
    Person,
    Level,
    Unassigned,
}

impl PeopleExplorerKind {
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "company" => Self::Company,
            "branch" => Self::Branch,
            "department" => Self::Department,
            "team" => Self::Team,
            "position" => Self::Position,
            "person" => Self::Person,
            "level" => Self::Level,
            "unassigned" => Self::Unassigned,
            _ => return None,
        })
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Company => "company",
            Self::Branch => "branch",
            Self::Department => "department",
            Self::Team => "team",
            Self::Position => "position",
            Self::Person => "person",
            Self::Level => "level",
            Self::Unassigned => "unassigned",
        }
    }
}

/// Retained `peopleExplorerTabs(kind, manage, pay)`, in retained order.
pub fn people_explorer_tabs(
    kind: PeopleExplorerKind,
    manage: bool,
    pay: bool,
) -> Vec<&'static str> {
    match kind {
        PeopleExplorerKind::Person => {
            let mut tabs = vec!["Profile"];
            if manage {
                tabs.extend(["Employment", "History"]);
            }
            if pay {
                tabs.push("Compensation");
            }
            tabs
        }
        PeopleExplorerKind::Position => {
            let mut tabs = vec!["Overview", "People"];
            if pay {
                tabs.push("Compensation");
            }
            if manage {
                tabs.push("History");
            }
            tabs
        }
        PeopleExplorerKind::Company | PeopleExplorerKind::Branch => {
            let mut tabs = vec!["Overview", "People", "Positions"];
            if manage {
                tabs.extend(["Changes", "Settings"]);
            }
            tabs
        }
        PeopleExplorerKind::Department | PeopleExplorerKind::Team => {
            let mut tabs = vec!["Overview", "People", "Positions"];
            if manage {
                tabs.push("Approvals");
            }
            tabs
        }
        PeopleExplorerKind::Level | PeopleExplorerKind::Unassigned => vec!["Overview", "Positions"],
    }
}

/// Retained: the archived person plan runs only for `people.manage`
/// (`selection(selection, archived && canManagePeople)`).
pub fn effective_archived(archived: bool, can_manage: bool) -> bool {
    archived && can_manage
}

pub fn valid_assignment_scope(scope: Option<&str>) -> bool {
    matches!(scope, Some("holding" | "branch" | "department"))
}

/// Retained `assertHoldingDirectoryScope` against the slug binding, plus
/// the in-crate `holding_directory` scope-kind validity guard.
pub fn scoped(actor: &PeopleExplorerActor, binding_id: &str) -> bool {
    binding_id == actor.holding_id
        && actor.scope_holding_id.as_deref() == Some(actor.holding_id.as_str())
        && actor.scope_company_id.as_deref() == Some(actor.company_id.as_str())
        && valid_assignment_scope(actor.assignment_scope.as_deref())
}

pub fn invalid_selection() -> BusinessError {
    BusinessError::invalid(
        "INVALID_EXPLORER_SELECTION",
        "Choose an organization item and section.",
    )
}

pub fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

pub fn item_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "EXPLORER_ITEM_NOT_FOUND",
        "This organization item is no longer available.",
    )
}

pub fn tab_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "EXPLORER_TAB_FORBIDDEN",
        "This detail section is not available to your role.",
    )
}

pub fn scope_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "HOLDING_SCOPE_REQUIRED",
        "Select an authorized Holding workspace.",
    )
}

pub fn assignment_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "HOLDING_DIRECTORY_FORBIDDEN",
        "Your work assignment is no longer active in this Holding.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_EXPLORER_DETAIL_UNAVAILABLE",
        "The native People Payroll explorer service is unavailable.",
    )
}

/// Retained `directoryPerson` miss (`404 PERSON_NOT_FOUND`).
pub fn person_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PERSON_NOT_FOUND",
        "Person not found in this workspace.",
    )
}

/// Retained `getPerson` gate (`403 PERSON_DETAILS_FORBIDDEN`): neither
/// `people.manage` nor compensation read/self access.
pub fn person_details_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERSON_DETAILS_FORBIDDEN",
        "Open the Holding directory to view this person's work contact details.",
    )
}

/// Retained lifecycle `readable` gate (`403 PERMISSION_REQUIRED`).
pub fn permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "People access is unavailable for this role.",
    )
}

pub fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_EXPLORER_DETAIL_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

pub fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 200
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
}

pub fn valid_slug(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// Retained route zod bounds for one change-search field.
pub fn valid_change(value: Option<&str>, max: usize, min: usize) -> bool {
    value.is_none_or(|v| v.len() >= min && v.len() <= max)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> PeopleExplorerActor {
        PeopleExplorerActor {
            holding_id: "h-1".into(),
            scope_holding_id: Some("h-1".into()),
            scope_company_id: Some("c-1".into()),
            company_id: "c-1".into(),
            user_id: "u-1".into(),
            assignment_id: "a-1".into(),
            role: Some("holding_owner".into()),
            assignment_scope: Some("holding".into()),
            permissions: vec!["people.manage".into()],
            branch_id: None,
            department_id: None,
        }
    }

    #[test]
    fn tabs_match_the_retained_projection() {
        assert_eq!(
            people_explorer_tabs(PeopleExplorerKind::Person, true, true),
            ["Profile", "Employment", "History", "Compensation"]
        );
        assert_eq!(
            people_explorer_tabs(PeopleExplorerKind::Person, false, false),
            ["Profile"]
        );
        assert_eq!(
            people_explorer_tabs(PeopleExplorerKind::Position, true, true),
            ["Overview", "People", "Compensation", "History"]
        );
        assert_eq!(
            people_explorer_tabs(PeopleExplorerKind::Company, true, false),
            ["Overview", "People", "Positions", "Changes", "Settings"]
        );
        assert_eq!(
            people_explorer_tabs(PeopleExplorerKind::Department, false, false),
            ["Overview", "People", "Positions"]
        );
        assert_eq!(
            people_explorer_tabs(PeopleExplorerKind::Level, true, true),
            ["Overview", "Positions"]
        );
        assert_eq!(
            people_explorer_tabs(PeopleExplorerKind::Unassigned, true, true),
            ["Overview", "Positions"]
        );
    }

    #[test]
    fn scope_and_archived_rules_match_the_retained_reads() {
        assert!(scoped(&actor(), "h-1"));
        assert!(!scoped(&actor(), "h-2"));
        let mut foreign = actor();
        foreign.scope_company_id = Some("c-2".into());
        assert!(!scoped(&foreign, "h-1"));
        assert!(effective_archived(true, true));
        assert!(!effective_archived(true, false));
        assert!(!effective_archived(false, true));
        assert!(valid_change(Some("c-1"), 200, 1));
        assert!(!valid_change(Some(""), 200, 1));
        assert!(!valid_change(Some("1234567890123"), 12, 0));
        assert!(valid_change(Some("123456789012"), 12, 0));
    }
}

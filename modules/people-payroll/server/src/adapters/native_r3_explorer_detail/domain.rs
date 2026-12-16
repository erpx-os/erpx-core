//! Pure selection/tab rules for the native R3 explorer-detail read. These
//! mirror the retained route zod bounds and `peopleExplorerTabs`
//! (`domain/people-explorer-detail.ts`); SQL lives in `postgres` and the
//! cross-owner aggregate stays a composition port.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExplorerTarget {
    pub host: String,
    pub holding_slug: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExplorerActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    /// W1: verified work role (`x-erpx-context-role`); binds $3 in
    /// the people-purchases current-allowed read (NULL = fail-closed
    /// miss, people_purchase_controls.rs:67-82).
    pub role: Option<String>,
    /// W2: assignment scope kind (`x-erpx-context-assignment-scope`),
    /// one of holding|branch|department (slice-B
    /// `valid_assignment_scope`, domain/native_r3_people_explorer_detail.rs:141-143).
    pub assignment_scope: Option<String>,
    /// W2: resolved workspace scope kind (`x-erpx-context-scope-kind`),
    /// TS `actor.scope.kind`. Distinct from assignment_scope: the
    /// organization change-scope predicate needs both
    /// (organization-work.ts:3, canManage && both == holding).
    pub scope_kind: Option<String>,
    /// W3: company beta workspace flag. Renders only from an exact
    /// `x-erpx-context-beta: true|false`; None = unknown and the
    /// administration leg must fail closed rather than guess
    /// (r63d04 draft 03B). Session-context source still owed (REPORT B3).
    pub beta: Option<bool>,
    /// W4: assigned modules (`x-erpx-context-modules`, comma-joined).
    pub modules: Vec<String>,
    /// W4: authority session id (`x-erpx-context-session`); None until
    /// the gateway renders one (PeopleCoreActor.session_id posture,
    /// native_r3_people_core/application.rs:110-114).
    pub session_id: Option<String>,
    /// K3: verified Holding display name (x-erpx-holding-name, minted
    /// by the gateway from the Account lease; TS actor.holdingName).
    /// None = header absent; BrandingBind falls back to its static bind.
    pub holding_name: Option<String>,
    pub permissions: Vec<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    /// W5: registered Holding slug for this target, from the validated
    /// route path (never a caller header); brands the branding `base`
    /// (r63d04 draft 04; slice-B slug param precedent).
    pub holding_slug: String,
}


impl ExplorerActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|p| p == permission)
    }
    pub fn can_manage(&self) -> bool {
        self.has("people.manage")
    }
    pub fn can_read_pay(&self) -> bool {
        self.has("people.compensation.read") || self.has("people.compensation.payroll")
    }
    /// Retained `hasModuleAccess(modules, id)`
    /// (platform/catalogue/src/module-access.ts:1-6: plain membership).
    pub fn has_module(&self, module: &str) -> bool {
        self.modules.iter().any(|m| m == module)
    }
    /// Retained authority `power()` owner short-circuit
    /// (organization authority_overview.rs:39-42): role
    /// `holding_owner` under a holding assignment scope.
    pub fn is_holding_owner(&self) -> bool {
        self.role.as_deref() == Some("holding_owner")
            && self.assignment_scope.as_deref() == Some("holding")
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SelectionKind {
    Company,
    Branch,
    Department,
    Team,
    Position,
    Person,
    Level,
    Unassigned,
}

impl SelectionKind {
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
    /// Organization-node kinds resolved through `organization_nodes`.
    pub fn is_node(self) -> bool {
        matches!(
            self,
            Self::Company
                | Self::Branch
                | Self::Department
                | Self::Team
                | Self::Position
                | Self::Level
        )
    }
}

/// Retained `peopleExplorerTabs(kind, manage, pay)`, in retained order.
pub fn people_explorer_tabs(kind: SelectionKind, manage: bool, pay: bool) -> Vec<&'static str> {
    match kind {
        SelectionKind::Person => {
            let mut tabs = vec!["Profile"];
            if manage {
                tabs.extend(["Employment", "History"]);
            }
            if pay {
                tabs.push("Compensation");
            }
            tabs
        }
        SelectionKind::Position => {
            let mut tabs = vec!["Overview", "People"];
            if pay {
                tabs.push("Compensation");
            }
            if manage {
                tabs.push("History");
            }
            tabs
        }
        SelectionKind::Company | SelectionKind::Branch => {
            let mut tabs = vec!["Overview", "People", "Positions"];
            if manage {
                tabs.extend(["Changes", "Settings"]);
            }
            tabs
        }
        SelectionKind::Department | SelectionKind::Team => {
            let mut tabs = vec!["Overview", "People", "Positions"];
            if manage {
                tabs.push("Approvals");
            }
            tabs
        }
        SelectionKind::Level | SelectionKind::Unassigned => vec!["Overview", "Positions"],
    }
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

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_EXPLORER_DETAIL_UNAVAILABLE",
        "The native People Payroll explorer service is unavailable.",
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

    #[test]
    fn tabs_match_the_retained_projection() {
        assert_eq!(
            people_explorer_tabs(SelectionKind::Person, true, true),
            ["Profile", "Employment", "History", "Compensation"]
        );
        assert_eq!(
            people_explorer_tabs(SelectionKind::Person, false, false),
            ["Profile"]
        );
        assert_eq!(
            people_explorer_tabs(SelectionKind::Position, true, true),
            ["Overview", "People", "Compensation", "History"]
        );
        assert_eq!(
            people_explorer_tabs(SelectionKind::Company, true, false),
            ["Overview", "People", "Positions", "Changes", "Settings"]
        );
        assert_eq!(
            people_explorer_tabs(SelectionKind::Department, false, false),
            ["Overview", "People", "Positions"]
        );
        assert_eq!(
            people_explorer_tabs(SelectionKind::Level, true, true),
            ["Overview", "Positions"]
        );
    }

    #[test]
    fn selection_bounds_match_the_route() {
        assert_eq!(SelectionKind::parse("person"), Some(SelectionKind::Person));
        assert_eq!(SelectionKind::parse("Persons"), None);
        assert!(valid_change(Some("c-1"), 200, 1));
        assert!(!valid_change(Some(""), 200, 1));
        assert!(!valid_change(Some("1234567890123"), 12, 0));
        assert!(valid_change(Some("123456789012"), 12, 0));
    }
}

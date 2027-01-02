//! Pure types and invariants for the native spending-template save.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Serialize;

pub const MAX_ID: usize = 200;
pub const MAX_EXCEPTIONS: usize = 100;
pub const MAX_REASON: usize = 1000;
/// Parity bound with the retained writer's `Number.MAX_SAFE_INTEGER` money
/// and version arithmetic: `expected_version + 1` must never overflow.
pub const MAX_SAFE: i64 = 9_007_199_254_740_991;

#[derive(Clone, Debug)]
pub struct SpendingQuery {
    pub company: String,
    pub user: String,
    pub assignment: String,
    pub permissions: Vec<String>,
    pub scope: String,
    pub branch: Option<String>,
    pub department: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SpendingException {
    pub position_id: Option<String>,
    pub request_kind: Option<String>,
    pub action: String,
    pub supervisor_user_id: Option<String>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SpendingInput {
    pub expected_version: i64,
    pub reason: String,
    pub exceptions: Vec<SpendingException>,
}

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "SPENDING_TEMPLATE_INVALID",
        "Use one bounded spending-template save.",
    )
}

pub fn forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_AUTHORITY_REQUIRED",
        "Company-authorized HR or an owner must manage spending templates.",
    )
}

pub fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_ID
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
}

fn bounded_text(value: &str, min: usize) -> bool {
    let trimmed = value.trim();
    trimmed.chars().count() >= min && trimmed.chars().count() <= MAX_REASON
}

impl SpendingQuery {
    pub fn validate(&self) -> Result<(), BusinessError> {
        if !valid_id(&self.company)
            || !valid_id(&self.user)
            || !valid_id(&self.assignment)
            || self.permissions.len() > 128
            || self.permissions.iter().any(|value| !valid_id(value))
            || self.branch.as_deref().is_some_and(|value| !valid_id(value))
            || self.department.as_deref().is_some_and(|value| !valid_id(value))
        {
            return Err(invalid());
        }
        if self.scope != "holding" || self.branch.is_some() || self.department.is_some() {
            return Err(forbidden());
        }
        if !self.permissions.iter().any(|value| value == "organization.manage") {
            return Err(forbidden());
        }
        Ok(())
    }
}

impl SpendingInput {
    /// Parity with `spendingTemplateSchema` shape bounds only. The selector
    /// uniqueness and named-supervisor rules are not shape facts: the
    /// retained application interleaves them per exception with the
    /// active-position check (selector, position, supervisor), so the owner
    /// store evaluates them in that order and this validation must not
    /// pre-empt an earlier exception's position failure.
    pub fn validate(&self) -> Result<(), BusinessError> {
        if self.expected_version < 1
            || self.expected_version > MAX_SAFE
            || !bounded_text(&self.reason, 3)
            || self.exceptions.len() > MAX_EXCEPTIONS
        {
            return Err(invalid());
        }
        for exception in &self.exceptions {
            if exception.position_id.as_deref().is_some_and(|value| !valid_id(value))
                || exception.supervisor_user_id.as_deref().is_some_and(|value| !valid_id(value))
                || !matches!(exception.request_kind.as_deref(), None | Some("expense" | "purchase" | "payment"))
                || !matches!(exception.action.as_str(), "skip_supervisor" | "named_supervisor")
                || !bounded_text(&exception.reason, 3)
            {
                return Err(invalid());
            }
        }
        Ok(())
    }
}

pub fn selector_required() -> BusinessError {
    BusinessError::invalid(
        "EXCEPTION_SELECTOR_REQUIRED",
        "Use a unique position or request type for each exception.",
    )
}

pub fn supervisor_required() -> BusinessError {
    BusinessError::invalid(
        "SUPERVISOR_REQUIRED",
        "Choose an independent supervisor for this exception.",
    )
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpendingResult {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpendingEnvelope {
    pub data: SpendingResult,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query() -> SpendingQuery {
        SpendingQuery {
            company: "acme-co".into(),
            user: "user-1".into(),
            assignment: "assignment-1".into(),
            permissions: vec!["organization.manage".into()],
            scope: "holding".into(),
            branch: None,
            department: None,
        }
    }

    fn input() -> SpendingInput {
        SpendingInput {
            expected_version: 1,
            reason: "Company default routing".into(),
            exceptions: vec![SpendingException {
                position_id: Some("pos-1".into()),
                request_kind: None,
                action: "named_supervisor".into(),
                supervisor_user_id: Some("sup-1".into()),
                reason: "Director approves".into(),
            }],
        }
    }

    #[test]
    fn valid_input_is_accepted() {
        assert!(input().validate().is_ok());
    }

    #[test]
    fn reason_bounds_count_unicode_scalars() {
        let mut at_limit = input();
        at_limit.reason = "😀".repeat(MAX_REASON);
        at_limit.exceptions[0].reason = "😀".repeat(MAX_REASON);
        assert!(at_limit.validate().is_ok());
        let mut over_limit = input();
        over_limit.reason = "😀".repeat(MAX_REASON + 1);
        assert!(over_limit.validate().is_err());
        let mut over_exception = input();
        over_exception.exceptions[0].reason = "😀".repeat(MAX_REASON + 1);
        assert!(over_exception.validate().is_err());
    }

    #[test]
    fn selector_and_supervisor_rules_are_deferred_to_the_store_interleave() {
        // Shape validation accepts these inputs; the owner store rejects
        // them per exception in selector, position, supervisor order so an
        // earlier inactive position still wins over a later supervisor gap.
        let mut dup = input();
        dup.exceptions.push(dup.exceptions[0].clone());
        assert!(dup.validate().is_ok());
        let mut empty = input();
        empty.exceptions[0].position_id = None;
        assert!(empty.validate().is_ok());
        let mut bad = input();
        bad.exceptions[0].supervisor_user_id = None;
        assert!(bad.validate().is_ok());
        assert_eq!(selector_required().code, "EXCEPTION_SELECTOR_REQUIRED");
        assert_eq!(supervisor_required().code, "SUPERVISOR_REQUIRED");
    }

    #[test]
    fn version_reason_and_exception_bounds_fail() {
        for mutate in [
            |value: &mut SpendingInput| value.expected_version = 0,
            |value: &mut SpendingInput| value.expected_version = MAX_SAFE + 1,
            |value: &mut SpendingInput| value.reason = "no".into(),
            |value: &mut SpendingInput| value.reason = "x".repeat(MAX_REASON + 1),
            |value: &mut SpendingInput| {
                value.exceptions = (0..=MAX_EXCEPTIONS)
                    .map(|index| SpendingException {
                        position_id: Some(format!("pos-{index}")),
                        request_kind: None,
                        action: "skip_supervisor".into(),
                        supervisor_user_id: None,
                        reason: "No supervisor needed".into(),
                    })
                    .collect();
            },
            |value: &mut SpendingInput| value.exceptions[0].request_kind = Some("refund".into()),
            |value: &mut SpendingInput| value.exceptions[0].action = "approve".into(),
            |value: &mut SpendingInput| value.exceptions[0].position_id = Some("../bad".into()),
            |value: &mut SpendingInput| value.exceptions[0].supervisor_user_id = Some("../bad".into()),
            |value: &mut SpendingInput| value.exceptions[0].reason = "no".into(),
        ] {
            let mut bad = input();
            mutate(&mut bad);
            assert_eq!(bad.validate(), Err(invalid()));
        }
        let mut boundary = input();
        boundary.expected_version = MAX_SAFE;
        assert!(boundary.validate().is_ok());
    }

    #[test]
    fn holding_fence_and_manage_permission_are_required() {
        assert!(query().validate().is_ok());
        let mut bad_company = query();
        bad_company.company = "../bad".into();
        assert_eq!(bad_company.validate(), Err(invalid()));
        let mut too_many = query();
        too_many.permissions = vec!["organization.manage".into(); 129];
        assert_eq!(too_many.validate(), Err(invalid()));
        let mut bad_permission = query();
        bad_permission.permissions = vec!["../bad".into()];
        assert_eq!(bad_permission.validate(), Err(invalid()));
        let mut branch_scoped = query();
        branch_scoped.scope = "branch".into();
        branch_scoped.branch = Some("branch-1".into());
        assert_eq!(branch_scoped.validate(), Err(forbidden()));
        let mut holding_with_branch = query();
        holding_with_branch.branch = Some("branch-1".into());
        assert_eq!(holding_with_branch.validate(), Err(forbidden()));
        let mut no_permission = query();
        no_permission.permissions = Vec::new();
        assert_eq!(no_permission.validate(), Err(forbidden()));
    }
}

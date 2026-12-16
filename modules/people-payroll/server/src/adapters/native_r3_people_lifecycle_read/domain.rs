//! Pure actor, gates and row helpers for the retained
//! `GET .../people/lifecycle` read (`peopleLifecycleData`). No I/O
//! here; row assembly lives in `application`.

use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};
use serde_json::Value;

/// Gateway-trusted actor shape for the lifecycle read gates.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LifecycleActor {
    pub company_id: String,
    pub holding_id: Option<String>,
    pub user_id: String,
    pub permissions: Vec<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

impl LifecycleActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }
}

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_LIFECYCLE_READ_REQUEST_INVALID",
        "Use one bounded Company identity.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_LIFECYCLE_READ_UNAVAILABLE",
        "The native People Payroll lifecycle read service is unavailable.",
    )
}

pub fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_LIFECYCLE_READ_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

/// Retained `readable()` gate (people-lifecycle domain): any of
/// `people.manage`, `iam.read`, `organization.manage`.
pub fn require_readable(actor: &LifecycleActor) -> Result<(), BusinessError> {
    if ["people.manage", "iam.read", "organization.manage"]
        .iter()
        .any(|permission| actor.has(permission))
    {
        return Ok(());
    }
    Err(BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "People access is unavailable for this role.",
    ))
}

/// Retained `visible()` row filter: branch/department match when the
/// actor is scoped.
pub fn visible(actor: &LifecycleActor, row: &Value) -> bool {
    let branch_ok = match &actor.branch_id {
        None => true,
        Some(branch) => row.get("branch_id").and_then(Value::as_str) == Some(branch.as_str()),
    };
    let department_ok = match &actor.department_id {
        None => true,
        Some(department) => {
            row.get("department_id").and_then(Value::as_str) == Some(department.as_str())
        }
    };
    branch_ok && department_ok
}

pub fn field_str<'a>(row: &'a Value, key: &str) -> Option<&'a str> {
    row.get(key).and_then(Value::as_str)
}

pub fn field_i64(row: &Value, key: &str) -> Option<i64> {
    row.get(key).and_then(Value::as_i64)
}

pub fn field_bool(row: &Value, key: &str) -> bool {
    row.get(key).and_then(Value::as_bool).unwrap_or(false)
}

pub fn valid_id(value: &str) -> bool {
    RecordId::new(value).is_ok()
        && !value.is_empty()
        && value.len() <= 200
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b':')
}

pub fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn readable_gate_matches_retained_permissions() {
        for permission in ["people.manage", "iam.read", "organization.manage"] {
            let actor = LifecycleActor {
                permissions: vec![permission.into()],
                ..Default::default()
            };
            assert!(require_readable(&actor).is_ok(), "{permission}");
        }
        let denied = LifecycleActor::default();
        let error = require_readable(&denied).unwrap_err();
        assert_eq!(error.code, "PERMISSION_REQUIRED");
        assert_eq!(error.message, "People access is unavailable for this role.");
    }

    #[test]
    fn visible_filters_on_branch_and_department() {
        let row = json!({"branch_id": "br-1", "department_id": null});
        let company = LifecycleActor::default();
        assert!(visible(&company, &row));
        let branch = LifecycleActor {
            branch_id: Some("br-1".into()),
            ..Default::default()
        };
        assert!(visible(&branch, &row));
        let other_branch = LifecycleActor {
            branch_id: Some("br-2".into()),
            ..Default::default()
        };
        assert!(!visible(&other_branch, &row));
        let department = LifecycleActor {
            department_id: Some("dep-1".into()),
            ..Default::default()
        };
        assert!(!visible(&department, &row));
    }
}

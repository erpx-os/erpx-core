//! Pure DTOs and gates for the two retained catch-all reads this slice
//! owns: `GET .../people/hire-handoffs` (`hireHandoffQueue`) and
//! `GET .../people/templates` (`peopleTemplatesData`). No I/O here.

use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};

/// One raw `talent_rd_hire_handoff_queue` row (`h.*` plus the plan's
/// aliases, in statement order). The retained route returns these rows
/// unshaped under `{data}`.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct QueueRow {
    pub id: String,
    pub offer_id: String,
    pub company_id: String,
    pub branch_id: String,
    pub department_id: Option<String>,
    pub candidate_id: String,
    pub source_offer_version: i64,
    pub status: String,
    pub created_at: i64,
    pub application_id: String,
    pub currency: String,
    pub base_amount_minor: i64,
    pub start_date: String,
    pub offer_version: i64,
    pub legal_name: String,
    pub candidate_version: i64,
    pub candidate_status: String,
    pub job_title: String,
    pub receipt_id: Option<String>,
    pub person_id: Option<String>,
    pub engagement_id: Option<String>,
}

/// One `peopleTemplatesData` template projection, in retained order.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct TemplateRow {
    pub id: String,
    pub name: String,
    pub version: i64,
    pub definition: serde_json::Value,
    #[serde(rename = "adoptedVersion")]
    pub adopted_version: Option<i64>,
}

/// `peopleTemplatesData` result under `{data}`.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct TemplatesData {
    pub templates: Vec<TemplateRow>,
    #[serde(rename = "canPublish")]
    pub can_publish: bool,
    #[serde(rename = "canAdopt")]
    pub can_adopt: bool,
}

/// Gateway-trusted actor shape for the two gates above.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CatchallActor {
    pub company_id: String,
    pub holding_id: Option<String>,
    pub permissions: Vec<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

impl CatchallActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }
}

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_CATCHALL_READS_REQUEST_INVALID",
        "Use one bounded Company identity.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_CATCHALL_READS_UNAVAILABLE",
        "The native People Payroll catch-all read service is unavailable.",
    )
}

pub fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_CATCHALL_READS_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

pub fn permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

/// Retained `companyScope` for `hireHandoffQueue` (people-handoffs domain).
pub fn company_hr_scope_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_HR_SCOPE_REQUIRED",
        "Use a Company HR or Legal assignment for the handoff.",
    )
}

/// Retained templates `scope()` holding gate.
pub fn holding_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "HOLDING_REQUIRED",
        "Choose a Company within a Holding.",
    )
}

/// `people.manage` gate for the queue; scope check runs first in TS
/// (`authorize` then `companyScope`), so permission wins on conflict.
pub fn require_queue(actor: &CatchallActor) -> Result<(), BusinessError> {
    if !actor.has("people.manage") {
        return Err(permission_required());
    }
    if actor.branch_id.is_some() || actor.department_id.is_some() {
        return Err(company_hr_scope_required());
    }
    Ok(())
}

/// `organization.manage` gate plus holding scope for templates data.
/// TS `scope()` (platform/holding) runs before `authorize`.
pub fn require_templates(actor: &CatchallActor) -> Result<&str, BusinessError> {
    let holding = actor.holding_id.as_deref().ok_or_else(holding_required)?;
    if !actor.has("organization.manage") {
        return Err(permission_required());
    }
    Ok(holding)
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

    #[test]
    fn queue_gate_mirrors_retained_order() {
        let actor = CatchallActor {
            permissions: vec!["people.manage".into()],
            ..Default::default()
        };
        assert!(require_queue(&actor).is_ok());
        let scoped = CatchallActor {
            permissions: vec!["people.manage".into()],
            branch_id: Some("br-1".into()),
            ..Default::default()
        };
        assert_eq!(scoped_code(&scoped), "COMPANY_HR_SCOPE_REQUIRED");
        let denied = CatchallActor {
            branch_id: Some("br-1".into()),
            ..Default::default()
        };
        assert_eq!(scoped_code(&denied), "PERMISSION_REQUIRED");
    }

    fn scoped_code(actor: &CatchallActor) -> String {
        require_queue(actor).unwrap_err().code.to_string()
    }

    #[test]
    fn templates_gate_checks_holding_before_permission() {
        let actor = CatchallActor::default();
        assert_eq!(
            require_templates(&actor).unwrap_err().code,
            "HOLDING_REQUIRED"
        );
        let actor = CatchallActor {
            holding_id: Some("hold-1".into()),
            ..Default::default()
        };
        assert_eq!(
            require_templates(&actor).unwrap_err().code,
            "PERMISSION_REQUIRED"
        );
    }

    #[test]
    fn payload_shapes_match_retained_envelopes() {
        let body = serde_json::to_string(&TemplatesData {
            templates: vec![TemplateRow {
                id: "t-1".into(),
                name: "HR".into(),
                version: 2,
                definition: serde_json::json!({"onboardingTasks": []}),
                adopted_version: None,
            }],
            can_publish: true,
            can_adopt: false,
        })
        .unwrap();
        assert_eq!(
            body,
            r#"{"templates":[{"id":"t-1","name":"HR","version":2,"definition":{"onboardingTasks":[]},"adoptedVersion":null}],"canPublish":true,"canAdopt":false}"#
        );
    }
}

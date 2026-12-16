//! Pure types and route rules for the native R3 evaluation family
//! (`GET|POST .../people/evaluation[...]`). Command-kind dispatch mirrors
//! the retired Next route table; People-owned reads live in `postgres` and
//! workspace/AI/command orchestration stays composition ports.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};

pub const MAX_BODY: usize = 64 * 1024;
pub const MAX_KEY: usize = 180;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EvaluationTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EvaluationActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub permissions: Vec<String>,
}

/// One mounted POST command, in the retired route's dispatch order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EvaluationCommandKind {
    SaveDefinition,
    ImportMarket,
    CreateAssessment,
    SaveAssessment,
    TransitionAssessment,
    AddEvidence,
    CreateCompensationDraft,
    ConfirmPayBasis,
    ApproveCompensation,
    CancelCompensation,
    QueueAi,
}

impl EvaluationCommandKind {
    /// `(path segments after the id, expected segment count)` shapes:
    /// returns the kind and whether the path carries an id segment.
    pub fn from_path(path: &[&str]) -> Option<(Self, bool)> {
        Some(match path {
            ["criteria"] => (Self::SaveDefinition, false),
            ["market-import"] => (Self::ImportMarket, false),
            ["assessments"] => (Self::CreateAssessment, false),
            ["assessments", _, "save"] => (Self::SaveAssessment, true),
            ["assessments", _, "transition"] => (Self::TransitionAssessment, true),
            ["assessments", _, "evidence"] => (Self::AddEvidence, true),
            ["assessments", _, "compensation"] => (Self::CreateCompensationDraft, true),
            ["basis", _] => (Self::ConfirmPayBasis, true),
            ["compensation", _, "approve"] => (Self::ApproveCompensation, true),
            ["compensation", _, "cancel"] => (Self::CancelCompensation, true),
            ["ai"] => (Self::QueueAi, false),
            _ => return None,
        })
    }
}

pub fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

pub fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

pub fn endpoint_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Evaluation endpoint not found.",
    )
}

pub fn command_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Evaluation command not found.",
    )
}

pub fn assessment_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Evaluation assessment not found.",
    )
}

pub fn evidence_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Evaluation evidence not found.",
    )
}

pub fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_EVALUATION_UNAVAILABLE",
        "The native People Payroll evaluation service is unavailable.",
    )
}

pub fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_EVALUATION_CONFIG_INVALID",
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

pub fn valid_origin(origin: &str) -> bool {
    origin.starts_with("https://")
        && origin.len() > 8
        && !origin.ends_with('/')
        && !origin[8..].contains('/')
        && !origin.contains('@')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_dispatch_matches_the_retired_route() {
        assert_eq!(
            EvaluationCommandKind::from_path(&["criteria"]),
            Some((EvaluationCommandKind::SaveDefinition, false))
        );
        assert_eq!(
            EvaluationCommandKind::from_path(&["assessments", "a-1", "save"]),
            Some((EvaluationCommandKind::SaveAssessment, true))
        );
        assert_eq!(
            EvaluationCommandKind::from_path(&["basis", "e-1"]),
            Some((EvaluationCommandKind::ConfirmPayBasis, true))
        );
        assert_eq!(
            EvaluationCommandKind::from_path(&["compensation", "d-1", "cancel"]),
            Some((EvaluationCommandKind::CancelCompensation, true))
        );
        for (path, kind, has_id) in [
            (
                &["market-import"][..],
                EvaluationCommandKind::ImportMarket,
                false,
            ),
            (
                &["assessments"][..],
                EvaluationCommandKind::CreateAssessment,
                false,
            ),
            (
                &["assessments", "a-1", "transition"][..],
                EvaluationCommandKind::TransitionAssessment,
                true,
            ),
            (
                &["assessments", "a-1", "evidence"][..],
                EvaluationCommandKind::AddEvidence,
                true,
            ),
            (
                &["assessments", "a-1", "compensation"][..],
                EvaluationCommandKind::CreateCompensationDraft,
                true,
            ),
            (
                &["compensation", "d-1", "approve"][..],
                EvaluationCommandKind::ApproveCompensation,
                true,
            ),
            (&["ai"][..], EvaluationCommandKind::QueueAi, false),
        ] {
            assert_eq!(
                EvaluationCommandKind::from_path(path),
                Some((kind, has_id)),
                "{path:?}"
            );
        }
        assert_eq!(
            EvaluationCommandKind::from_path(&["assessments", "a-1"]),
            None
        );
        assert_eq!(EvaluationCommandKind::from_path(&["unknown"]), None);
        assert_eq!(EvaluationCommandKind::from_path(&[]), None);
    }

    #[test]
    fn bounds_are_pure() {
        assert!(valid_id("as-1"));
        assert!(!valid_id("a b"));
        assert!(!valid_slug("Acme"));
        assert!(valid_origin("https://acme.test"));
    }
}

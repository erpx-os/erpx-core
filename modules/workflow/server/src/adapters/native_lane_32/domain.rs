//! Pure types, validation and invariants for lane-32 Workflow failed-metrics
//! reads. No SQL and no I/O live here.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Serialize;

/// One registered private native owner target.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LaneTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

/// Strictly typed response shape: a non-negative dead-letter count.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct FailedMetrics {
    pub count: i64,
}

impl FailedMetrics {
    pub fn new(count: i64) -> Result<Self, BusinessError> {
        if count < 0 {
            return Err(unavailable());
        }
        Ok(Self { count })
    }
}

pub(crate) fn unauthenticated() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "WORKFLOW_FAILED_METRICS_READ_UNAUTHENTICATED",
        "Sign in with a current work context.",
    )
}

pub fn valid_actor(company_id: &str, user_id: &str, assignment_id: &str) -> Result<(), BusinessError> {
    for value in [company_id, user_id, assignment_id] {
        if value.is_empty() || value.chars().count() > 200 {
            return Err(unauthenticated());
        }
    }
    Ok(())
}

pub(crate) fn invalid() -> BusinessError {
    BusinessError::invalid(
        "WORKFLOW_FAILED_METRICS_READ_INVALID",
        "Use one bounded Workflow failed-metrics read.",
    )
}

pub(crate) fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORKFLOW_FAILED_METRICS_READ_UNAVAILABLE",
        "The native Workflow failed-metrics reader is unavailable.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_a_non_negative_count() {
        assert_eq!(FailedMetrics::new(0).unwrap().count, 0);
        assert_eq!(FailedMetrics::new(7).unwrap().count, 7);
    }

    #[test]
    fn rejects_a_negative_count() {
        assert_eq!(
            FailedMetrics::new(-1).unwrap_err().code,
            "WORKFLOW_FAILED_METRICS_READ_UNAVAILABLE"
        );
    }

    #[test]
    fn valid_actor_requires_bounded_company_user_and_assignment() {
        assert!(valid_actor("company-1", "user-1", "assignment-1").is_ok());
        for bad in ["", &"c".repeat(201)] {
            assert_eq!(
                valid_actor(bad, "user-1", "assignment-1").unwrap_err().code,
                "WORKFLOW_FAILED_METRICS_READ_UNAUTHENTICATED"
            );
            assert!(valid_actor("company-1", bad, "assignment-1").is_err());
            assert!(valid_actor("company-1", "user-1", bad).is_err());
        }
        assert!(valid_actor(&"é".repeat(200), "user-1", "assignment-1").is_ok());
        assert!(valid_actor(&"é".repeat(201), "user-1", "assignment-1").is_err());
    }

    #[test]
    fn pins_the_response_shape() {
        assert_eq!(
            serde_json::to_string(&FailedMetrics::new(7).unwrap()).unwrap(),
            r#"{"count":7}"#
        );
    }
}

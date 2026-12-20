//! Owner vocabulary for the native employee-request override read.
//!
//! The Records owner owns the `employee_requests` projection (the same frozen
//! head the department-override pending read uses) and the admitted
//! department-step predicate. TypeScript never sees either token: the owner
//! executes this statement on its Holding pool and returns the typed row plus
//! `canOverride`. This is the owner-local counterpart of the route the
//! TypeScript client in `native-employee-request-override/client.ts` calls.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// Owner route served by this module's axum ingress. It mirrors the path the
/// retained composition ingress mounts; composition mounting is unchanged.
pub const PATH: &str = "/api/v1/holdings/{holding_slug}/requests/{request_id}/override";

/// The largest integer JavaScript represents exactly. PostgreSQL `bigint`
/// values beyond it are rejected instead of silently rounded.
pub const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

/// Bounded plain actor identities an internal caller may supply. No session,
/// cookie or authority token crosses this surface.
#[derive(Clone, Debug)]
pub struct OverrideActorFacts {
    pub user_id: String,
    pub assignment_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// The request facts the staff override check reads.
#[derive(Clone, Debug)]
pub struct OverrideRequestFacts {
    pub requester_user_id: String,
    pub created_by: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// The owner statement: the frozen projection scoped to one `(id, company_id)`
/// row. Only those two identities are bound; no caller-supplied SQL exists.
pub fn override_row_sql() -> String {
    format!(
        "SELECT * FROM ({}) r WHERE r.\"id\"=$1 AND r.\"company_id\"=$2",
        crate::adapters::owner_projection_head::employee_requests_projection()
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "RECORDS_OVERRIDE_READ_UNAVAILABLE",
        "The native employee-request override read is unavailable.",
    )
}

pub fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

pub fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "REQUEST_NOT_FOUND",
        "Request not found.",
    )
}

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "REQUEST_OVERRIDE_READ_INVALID",
        "Use one bounded company identity and request id.",
    )
}

pub fn numeric_overflow() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "DATABASE_NUMBER_OUT_OF_RANGE",
        "The request could not be completed.",
    )
}

/// Company identities, request ids and plain actor identifiers are bounded
/// text without control characters, rejected before they reach sqlx.
pub fn valid_id(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 200 && !value.chars().any(char::is_control)
}

/// Holding slugs are the registered lowercase identifiers.
pub fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_'
        })
}

pub fn valid_actor(actor: &OverrideActorFacts) -> bool {
    valid_id(&actor.user_id)
        && valid_id(&actor.assignment_id)
        && actor.branch_id.as_deref().is_none_or(valid_id)
        && actor.department_id.as_deref().is_none_or(valid_id)
}

/// The current approval step when the row waits at an overridable department
/// approval. Malformed approval JSON is not overridable, never an error.
pub fn overridable_step(state: &str, approval_json: &str) -> Option<serde_json::Value> {
    if state != "awaiting_approval" {
        return None;
    }
    let approval: serde_json::Value = serde_json::from_str(approval_json).ok()?;
    let index = approval
        .get("currentStep")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0) as usize;
    let step = approval
        .get("route")?
        .get("steps")?
        .as_array()?
        .get(index)?
        .clone();
    if step.get("stage").and_then(serde_json::Value::as_str) != Some("department_approval") {
        return None;
    }
    Some(step)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statement_is_owner_local_and_scoped_by_company_and_id() {
        let sql = override_row_sql();
        let projection = crate::adapters::owner_projection_head::employee_requests_projection();
        assert!(sql.starts_with("SELECT * FROM (SELECT \"id\",\"company_id\","));
        assert!(sql.contains(projection));
        assert!(sql.contains("r.\"id\"=$1"));
        assert!(sql.contains("r.\"company_id\"=$2"));
        assert_eq!(sql.matches('?').count(), 0);
        for write in [
            "INSERT INTO",
            "DELETE FROM",
            "UPDATE ",
            "FOR UPDATE",
            "LOCK TABLE",
        ] {
            assert!(!sql.contains(write));
        }
    }

    #[test]
    fn text_bounds_count_unicode_scalars() {
        assert!(valid_id(&"ก".repeat(200)));
        assert!(valid_id(&"😀".repeat(200)));
        assert!(!valid_id(&"😀".repeat(201)));
        assert!(valid_slug(&"a".repeat(128)));
        assert!(!valid_slug(&"a".repeat(129)));
    }

    #[test]
    fn unsafe_bigints_fail_closed() {
        assert!(MAX_SAFE_INTEGER.unsigned_abs() <= MAX_SAFE_INTEGER as u64);
        assert!(i64::MIN.unsigned_abs() > MAX_SAFE_INTEGER as u64);
        assert!(i64::MAX.unsigned_abs() > MAX_SAFE_INTEGER as u64);
    }

    #[test]
    fn acceptance_follows_state_and_department_step() {
        let department = r#"{"currentStep":0,"route":{"steps":[{"stage":"department_approval","userId":"maker"}]}}"#;
        assert!(overridable_step("awaiting_approval", department).is_some());
        let wrong_stage = r#"{"currentStep":0,"route":{"steps":[{"stage":"accounts_approval"}]}}"#;
        assert!(overridable_step("awaiting_approval", wrong_stage).is_none());
        assert!(overridable_step("draft", department).is_none());
        assert!(overridable_step("awaiting_approval", "not json").is_none());
        assert!(overridable_step("awaiting_approval", "{}").is_none());
    }

    #[test]
    fn bounded_identifiers_reject_empty_long_and_control() {
        assert!(valid_id("company-1"));
        assert!(!valid_id(""));
        assert!(!valid_id(&"x".repeat(201)));
        assert!(!valid_id("a\u{1}b"));
        assert!(valid_slug("acme-1"));
        assert!(!valid_slug("Acme"));
    }
}

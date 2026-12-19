//! Owner vocabulary for the native department override pending-request read.
//!
//! The Records owner owns the `employee_requests` projection and the admitted
//! department-approval predicate. TypeScript never sees either token: the owner
//! executes this statement on its Holding pool and returns typed rows.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// Owner route served by the mounted Records router.
pub const PATH: &str =
    "/api/v1/holdings/{holding_slug}/records/department-override-pending-requests";

/// The admitted predicate over the frozen owner projection.
const PENDING_PREDICATE: &str = " WHERE company_id=$1 AND state='awaiting_approval' AND approval_json::jsonb->'route'->'steps'->COALESCE((approval_json::jsonb->>'currentStep')::integer,0)->>'stage'='department_approval' ORDER BY updated_at DESC LIMIT 150";

/// The owner statement. The projection bytes are the owner's frozen
/// `employee_requests` head, so this read cannot drift from the owner's other
/// projections. Only the company identity is bound.
pub fn pending_requests_sql() -> String {
    format!(
        "{}{}",
        crate::adapters::owner_projection_head::employee_requests_projection(),
        PENDING_PREDICATE
    )
}

/// The largest integer JavaScript represents exactly. PostgreSQL `bigint`
/// values beyond it are rejected instead of silently rounded.
pub const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

/// One pending department-override request row.
#[derive(Clone, Debug, serde::Serialize)]
pub struct PendingRequest {
    pub id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub kind: String,
    pub category: String,
    pub title: String,
    pub description: String,
    pub location: String,
    pub impact: String,
    pub needed_date: Option<String>,
    pub items_json: String,
    pub currency: String,
    pub requester_user_id: String,
    pub created_by: String,
    pub parent_request_id: Option<String>,
    pub state: String,
    pub team_id: Option<String>,
    pub assignee_user_id: Option<String>,
    pub routing_json: String,
    pub approval_json: String,
    pub blocked_reason: Option<String>,
    pub resolution: String,
    pub purchase_order_id: Option<String>,
    pub handover_json: String,
    pub version: i64,
    pub evidence_version: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub engagement_id: Option<String>,
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "RECORDS_DEPARTMENT_OVERRIDE_PENDING_UNAVAILABLE",
        "The native Records department override pending read is unavailable.",
    )
}

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "RECORDS_DEPARTMENT_OVERRIDE_PENDING_INVALID",
        "Use one bounded company identity for the department override pending read.",
    )
}

pub fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

pub fn numeric_overflow() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "DATABASE_NUMBER_OUT_OF_RANGE",
        "The request could not be completed.",
    )
}

/// Company identities are bounded text without control characters.
pub fn valid_company(value: &str) -> bool {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statement_is_owner_local_and_read_only() {
        let sql = pending_requests_sql();
        assert!(sql.starts_with("SELECT \"id\",\"company_id\","));
        assert!(sql.ends_with("ORDER BY updated_at DESC LIMIT 150"));
        assert_eq!(sql.matches("company_id=$1").count(), 1);
        assert_eq!(sql.matches('?').count(), 0);
        for write in [
            "INSERT INTO",
            "DELETE FROM",
            "UPDATE ",
            "FOR UPDATE",
            "FOR SHARE",
            "LOCK TABLE",
        ] {
            assert!(!sql.contains(write));
        }
    }

    #[test]
    fn statement_reuses_the_frozen_owner_projection() {
        let projection = crate::adapters::owner_projection_head::employee_requests_projection();
        assert!(pending_requests_sql().starts_with(projection));
        assert_eq!(projection.len(), 431);
    }

    #[test]
    fn text_bounds_count_unicode_scalars() {
        assert!(valid_company(&"ก".repeat(200)));
        assert!(valid_company(&"😀".repeat(200)));
        assert!(!valid_company(&"😀".repeat(201)));
        assert!(valid_slug(&"a".repeat(128)));
        assert!(!valid_slug(&"a".repeat(129)));
    }
}

//! Pure owner contract helpers for the native staff-settings commands.
//!
//! Statement literals and error vocabulary are owner facts. No pool, no
//! transaction and no transport live in this module.

pub use crate::application::staff_settings::{
    DEPARTMENT_HEAD, LEVEL_ASSIGN, LEVEL_CREATE, LEVEL_UPDATE,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

pub const LEVEL_SELECT_SQL: &str =
    "SELECT level_number,version FROM staff_levels WHERE id=$1 AND company_id=$2 FOR UPDATE";
pub const LEVEL_IN_USE_SQL: &str = "SELECT EXISTS(SELECT 1 FROM hr_engagements e \
     JOIN hr_people p ON p.id=e.person_id AND p.company_id=e.company_id \
     WHERE e.company_id=$1 AND e.level_id=$2 AND e.status='active' AND p.user_id IS NOT NULL) OR \
     EXISTS(SELECT 1 FROM organization_positions WHERE company_id=$1 AND level_id=$2 AND active=1)";
pub const DEPARTMENT_SELECT_SQL: &str =
    "SELECT 1 FROM organization_nodes WHERE id=$1 AND company_id=$2 AND kind='department'";
pub const ORGANIZATION_SNAPSHOT_SQL: &str = "SELECT to_jsonb(s)::text FROM (SELECT \
     (SELECT COALESCE(jsonb_agg(to_jsonb(p) ORDER BY p.id),'[]'::jsonb) FROM hr_people p WHERE p.company_id=$1) AS people,\
     (SELECT COALESCE(jsonb_agg(to_jsonb(e) ORDER BY e.id),'[]'::jsonb) FROM hr_engagements e WHERE e.company_id=$1) AS engagements,\
     (SELECT COALESCE(jsonb_agg(to_jsonb(o) ORDER BY o.id),'[]'::jsonb) FROM organization_positions o WHERE o.company_id=$1) AS positions,\
     (SELECT COALESCE(jsonb_agg(to_jsonb(l) ORDER BY l.id),'[]'::jsonb) FROM staff_levels l WHERE l.company_id=$1) AS levels,\
     (SELECT COALESCE(jsonb_agg(to_jsonb(n) ORDER BY n.id),'[]'::jsonb) FROM organization_nodes n WHERE n.company_id=$1) AS nodes) s";

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "OPERATIONS_STAFF_SETTINGS_UNAVAILABLE",
        "The native staff settings write is unavailable.",
    )
}

pub fn version_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "VERSION_CONFLICT",
        "This staff record changed. Reload and review before retrying.",
    )
}

pub fn immutable_level_number() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "LEVEL_NUMBER_IMMUTABLE",
        "Map staff explicitly to a different level; existing numbered levels keep their meaning.",
    )
}

pub fn level_in_use() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "LEVEL_IN_USE",
        "Reassign active staff and positions before deactivating this level.",
    )
}

pub fn engagement_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ENGAGEMENT_NOT_FOUND",
        "Engagement not found.",
    )
}

pub fn level_inactive() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "LEVEL_INACTIVE",
        "Choose an active staff level.",
    )
}

pub fn head_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "HEAD_UNAVAILABLE",
        "Choose active company staff with a linked account.",
    )
}

/// A cross-owner fact that cannot be witnessed in this transaction. Never
/// silently skip organization validation or a level-default recommendation.
pub fn cross_owner_port_required(fact: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "STAFF_SETTINGS_CROSS_OWNER_PORT_REQUIRED",
        fact,
    )
}

pub fn idempotency_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

pub fn valid_id(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 180 && !value.contains('\0') && !value.contains('/')
}

/// Stable request fingerprint. The canonical wire keeps camelCase field names
/// so a replay is compared against exactly the same bytes the owner committed.
pub fn fingerprint(operation: &str, record_id: &str, body: &serde_json::Value) -> String {
    serde_json::Value::String(format!(
        "{}:{}:{}",
        operation,
        record_id,
        serde_json::to_string(body).unwrap_or_default()
    ))
    .as_str()
    .unwrap_or_default()
    .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_is_stable_for_the_same_wire() {
        let body = serde_json::json!({"code":"L1","name":"One","rank":1});
        assert_eq!(
            fingerprint(LEVEL_CREATE, "level-1", &body),
            fingerprint(LEVEL_CREATE, "level-1", &body)
        );
        assert_ne!(
            fingerprint(LEVEL_CREATE, "level-1", &body),
            fingerprint(LEVEL_UPDATE, "level-1", &body)
        );
    }

    #[test]
    fn ids_refuse_separators_and_empty_input() {
        assert!(valid_id("level-1"));
        assert!(!valid_id(""));
        assert!(!valid_id("a/b"));
    }

    #[test]
    fn id_bound_counts_unicode_scalars_not_bytes() {
        assert!(valid_id(&"\u{00e9}".repeat(180)));
        assert!(!valid_id(&"\u{00e9}".repeat(181)));
        assert!(valid_id(&"\u{1f600}".repeat(180)));
        assert!(!valid_id(&"\u{1f600}".repeat(181)));
    }
}

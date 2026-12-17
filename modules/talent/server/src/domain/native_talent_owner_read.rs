//! Pure domain for the native Talent owner-read route (W1).
//!
//! The route executes an allow-listed subset of the caller-unit read
//! registry (`adapters/native_talent_read_sql::read_statement`) on one
//! owner unit and returns `{data:{rows}}`. The allow-list is exactly the
//! W1 subset unblocking transport caller rows 7/9 (r10w30 section 5):
//! the two product-entry reads, the assignment-version read, the
//! candidate/offer file source-image witness captures and the nine
//! `talent_rd_scope_*` authority reads. Lock statements
//! (`talent_rd_owner_source_locks` and kin), deferred witness guards
//! (`talent_gd_*`), every other source image and every non-W1 read kind
//! stay caller-unit planned statements and never execute here: a lock
//! taken on this route's unit would release at route-txn end and a
//! deferred guard must run at the caller's commit. No SQL text crosses
//! the wire; `kind` selects the owner statement and `values` are its
//! positional binds only.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;

/// Longest accepted string bind. Every allow-listed bind is an id, a
/// scope id, a role or a version; the bound is a fail-closed wire limit,
/// not a value derivation.
pub const MAX_BIND_LEN: usize = 1024;

/// The only kinds this route executes, with their exact bind counts.
/// The Postgres adapter re-resolves each kind in the read registry and
/// fails closed on any mismatch, so this list cannot drift from the
/// owner-authored statements.
pub const OWNER_READ_KINDS: &[(&str, usize)] = &[
    ("talent_rd_product_hire_entry", 7),
    ("talent_rd_product_candidate_privacy", 16),
    ("talent_rd_assignment_version", 4),
    ("talent_rd_candidate_source_image_file", 2),
    ("talent_rd_offer_source_image_file", 6),
    ("talent_rd_scope_records_read", 6),
    ("talent_rd_scope_records_review", 6),
    ("talent_rd_scope_records_write", 6),
    ("talent_rd_scope_talent_documents_read", 6),
    ("talent_rd_scope_talent_documents_manage", 6),
    ("talent_rd_scope_people_manage", 6),
    ("talent_rd_scope_legal_hold", 6),
    ("talent_rd_scope_legal_hold_release", 6),
    ("talent_rd_scope_legal_destroy", 6),
];

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "TALENT_OWNER_READ_INVALID",
        "Use an allow-listed Talent owner read with its exact binds.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_TALENT_OWNER_READ_UNAVAILABLE",
        "The native Talent owner read is unavailable.",
    )
}

/// Bind count for an allow-listed kind; any other kind fails closed.
pub fn owner_read_binds(kind: &str) -> Option<usize> {
    OWNER_READ_KINDS
        .iter()
        .find(|(entry, _)| *entry == kind)
        .map(|(_, binds)| *binds)
}

/// Validate the positional binds for one allow-listed kind before SQL:
/// exact count, scalar JSON only (string, integer, boolean or null —
/// the shapes the retired TS bridge sent), bounded strings without NUL.
pub fn validate_values(kind: &str, values: &[Value]) -> Result<(), BusinessError> {
    let binds = owner_read_binds(kind).ok_or_else(invalid)?;
    if values.len() != binds {
        return Err(invalid());
    }
    for value in values {
        match value {
            Value::Null | Value::Bool(_) => {}
            Value::Number(number) => {
                if !number.is_i64() {
                    return Err(invalid());
                }
            }
            Value::String(text) => {
                if text.chars().count() > MAX_BIND_LEN || text.contains('\u{0000}') {
                    return Err(invalid());
                }
            }
            Value::Array(_) | Value::Object(_) => return Err(invalid()),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn allowlist_is_exactly_the_w1_subset() {
        assert_eq!(OWNER_READ_KINDS.len(), 14);
        assert_eq!(owner_read_binds("talent_rd_product_hire_entry"), Some(7));
        assert_eq!(
            owner_read_binds("talent_rd_product_candidate_privacy"),
            Some(16)
        );
        assert_eq!(owner_read_binds("talent_rd_assignment_version"), Some(4));
        assert_eq!(
            owner_read_binds("talent_rd_candidate_source_image_file"),
            Some(2)
        );
        assert_eq!(
            owner_read_binds("talent_rd_offer_source_image_file"),
            Some(6)
        );
        for (kind, binds) in OWNER_READ_KINDS
            .iter()
            .filter(|(kind, _)| kind.contains("_scope_"))
        {
            assert_eq!(*binds, 6, "{kind}");
            assert_eq!(owner_read_binds(kind), Some(6));
        }
        // Locks, deferred guards and non-W1 reads never execute here.
        for excluded in [
            "talent_rd_owner_source_locks",
            "talent_rd_attachment_source_locks",
            "talent_rd_package_obligation_locks",
            "talent_rd_package_obligation_facts",
            "talent_rd_assignment_share_lock",
            "talent_gd_file_authority",
            "talent_gd_candidate_source_image_file",
            "talent_gd_offer_source_image_file",
            "talent_rd_candidate_source_image",
            "talent_rd_offer_source_image",
            "talent_rd_requisition_source_image_file",
            "talent_rd_application_source_image_file",
            "talent_rd_proposal_source_image_file",
            "talent_rd_handoff_source_image_file",
            "talent_rd_metric_authority",
            "talent_rd_workspace_record_read",
            "SELECT * FROM talent_candidates",
            "",
        ] {
            assert_eq!(owner_read_binds(excluded), None, "{excluded}");
        }
    }

    #[test]
    fn binds_must_match_count_and_stay_scalar() {
        let kind = "talent_rd_assignment_version";
        assert!(
            validate_values(
                kind,
                &[
                    json!("assignment-1"),
                    json!("user-1"),
                    json!("company-1"),
                    json!("role-1")
                ],
            )
            .is_ok()
        );
        assert!(
            validate_values(
                kind,
                &[
                    json!("assignment-1"),
                    json!("user-1"),
                    json!("company-1"),
                    json!(3)
                ],
            )
            .is_ok()
        );
        assert!(validate_values(kind, &[json!("assignment-1")]).is_err());
        assert!(
            validate_values(
                kind,
                &[
                    json!("assignment-1"),
                    json!("user-1"),
                    json!("company-1"),
                    json!(1.5)
                ],
            )
            .is_err()
        );
        assert!(
            validate_values(
                kind,
                &[
                    json!("assignment-1"),
                    json!("user-1"),
                    json!("company-1"),
                    json!(["role"])
                ],
            )
            .is_err()
        );
        assert!(
            validate_values(
                kind,
                &[
                    json!("assignment-1"),
                    json!("user-1"),
                    json!("company-1"),
                    json!({"role": 1})
                ],
            )
            .is_err()
        );
        assert!(
            validate_values(
                kind,
                &[
                    json!("assignment-1"),
                    json!("user-1"),
                    json!("company-1"),
                    json!("role\0x")
                ],
            )
            .is_err()
        );
        assert!(validate_values("talent_rd_owner_source_locks", &[],).is_err());
        // Nullable scope binds keep the retired bridge shape.
        assert!(
            validate_values(
                "talent_rd_scope_people_manage",
                &[
                    json!("assignment-1"),
                    json!("user-1"),
                    json!("role-1"),
                    json!("company-1"),
                    Value::Null,
                    Value::Null,
                ],
            )
            .is_ok()
        );
        assert!(
            validate_values(
                "talent_rd_scope_people_manage",
                &[
                    json!("assignment-1"),
                    json!("user-1"),
                    json!("role-1"),
                    json!("company-1"),
                    json!(true),
                    Value::Null,
                ],
            )
            .is_ok()
        );
    }

    #[test]
    fn string_bind_bound_counts_unicode_scalars() {
        let kind = "talent_rd_assignment_version";
        let at_limit = [
            json!("assignment-1"),
            json!("user-1"),
            json!("company-1"),
            json!("ก".repeat(MAX_BIND_LEN)),
        ];
        assert!(validate_values(kind, &at_limit).is_ok());
        let emoji_at_limit = [
            json!("assignment-1"),
            json!("user-1"),
            json!("company-1"),
            json!("😀".repeat(MAX_BIND_LEN)),
        ];
        assert!(validate_values(kind, &emoji_at_limit).is_ok());
        let over_limit = [
            json!("assignment-1"),
            json!("user-1"),
            json!("company-1"),
            json!("ก".repeat(MAX_BIND_LEN + 1)),
        ];
        assert!(validate_values(kind, &over_limit).is_err());
    }
}

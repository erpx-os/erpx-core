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

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OwnerReadActor {
    pub company_id: String,
    pub actor_id: String,
    pub assignment_id: String,
    pub role: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

fn actor_text(value: &str) -> Result<(), BusinessError> {
    if value.is_empty() || value.chars().count() > MAX_BIND_LEN || value.contains('\u{0000}') {
        return Err(invalid());
    }
    Ok(())
}

impl OwnerReadActor {
    pub fn new(
        company_id: &str,
        actor_id: &str,
        assignment_id: &str,
        role: &str,
        branch_id: Option<&str>,
        department_id: Option<&str>,
    ) -> Result<Self, BusinessError> {
        actor_text(company_id)?;
        actor_text(actor_id)?;
        actor_text(assignment_id)?;
        actor_text(role)?;
        if let Some(value) = branch_id {
            actor_text(value)?;
        }
        if let Some(value) = department_id {
            actor_text(value)?;
        }
        Ok(Self {
            company_id: company_id.to_owned(),
            actor_id: actor_id.to_owned(),
            assignment_id: assignment_id.to_owned(),
            role: role.to_owned(),
            branch_id: branch_id.map(str::to_owned),
            department_id: department_id.map(str::to_owned),
        })
    }
}

pub fn company_bind_indexes(kind: &str) -> Option<&'static [usize]> {
    match kind {
        "talent_rd_product_hire_entry" | "talent_rd_product_candidate_privacy" => Some(&[0]),
        "talent_rd_assignment_version" => Some(&[2]),
        _ if kind.starts_with("talent_rd_scope_") && owner_read_binds(kind) == Some(6) => {
            Some(&[3])
        }
        _ => None,
    }
}

fn expect_text(values: &[Value], index: usize, expected: &str) -> Result<(), BusinessError> {
    match values.get(index) {
        Some(Value::String(value)) if value == expected => Ok(()),
        _ => Err(invalid()),
    }
}

fn expect_scope(
    values: &[Value],
    index: usize,
    expected: &Option<String>,
) -> Result<(), BusinessError> {
    match (values.get(index), expected) {
        (Some(Value::Null), None) => Ok(()),
        (Some(Value::String(value)), Some(expected)) if value == expected => Ok(()),
        _ => Err(invalid()),
    }
}

fn expect_triple(
    values: &[Value],
    base: usize,
    actor: &OwnerReadActor,
) -> Result<(), BusinessError> {
    expect_text(values, base, &actor.assignment_id)?;
    expect_text(values, base + 1, &actor.actor_id)?;
    expect_text(values, base + 2, &actor.role)
}

pub fn apply_actor(
    kind: &str,
    values: &[Value],
    actor: &OwnerReadActor,
) -> Result<Vec<Value>, BusinessError> {
    validate_values(kind, values)?;
    let company = company_bind_indexes(kind).ok_or_else(invalid)?;
    match kind {
        "talent_rd_product_hire_entry" => {
            expect_text(values, 0, &actor.company_id)?;
            expect_triple(values, 2, actor)?;
            expect_text(values, 5, &actor.assignment_id)?;
        }
        "talent_rd_product_candidate_privacy" => {
            expect_text(values, 0, &actor.company_id)?;
            for base in [2usize, 5, 8, 11] {
                expect_triple(values, base, actor)?;
            }
            expect_text(values, 14, &actor.assignment_id)?;
        }
        "talent_rd_assignment_version" => {
            expect_text(values, 0, &actor.assignment_id)?;
            expect_text(values, 1, &actor.actor_id)?;
            expect_text(values, 2, &actor.company_id)?;
            expect_text(values, 3, &actor.role)?;
        }
        _ if kind.starts_with("talent_rd_scope_") => {
            expect_triple(values, 0, actor)?;
            expect_text(values, 3, &actor.company_id)?;
            expect_scope(values, 4, &actor.branch_id)?;
            expect_scope(values, 5, &actor.department_id)?;
        }
        _ => return Err(invalid()),
    }
    let mut bound = values.to_vec();
    for index in company {
        bound[*index] = Value::String(actor.company_id.clone());
    }
    Ok(bound)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn allowlist_is_exactly_the_w1_subset() {
        assert_eq!(OWNER_READ_KINDS.len(), 12);
        assert_eq!(owner_read_binds("talent_rd_product_hire_entry"), Some(7));
        assert_eq!(
            owner_read_binds("talent_rd_product_candidate_privacy"),
            Some(16)
        );
        assert_eq!(owner_read_binds("talent_rd_assignment_version"), Some(4));
        assert_eq!(
            owner_read_binds("talent_rd_candidate_source_image_file"),
            None
        );
        assert_eq!(owner_read_binds("talent_rd_offer_source_image_file"), None);
        for (kind, _) in OWNER_READ_KINDS {
            assert!(company_bind_indexes(kind).is_some(), "{kind}");
        }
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

    #[test]
    fn apply_actor_derives_company_and_rejects_foreign_binds() {
        let actor = OwnerReadActor::new(
            "company-1",
            "user-1",
            "assignment-1",
            "role-1",
            Some("branch-1"),
            None,
        )
        .unwrap();
        let bound = apply_actor(
            "talent_rd_assignment_version",
            &[
                json!("assignment-1"),
                json!("user-1"),
                json!("company-1"),
                json!("role-1"),
            ],
            &actor,
        )
        .unwrap();
        assert_eq!(bound[2], json!("company-1"));
        assert!(
            apply_actor(
                "talent_rd_assignment_version",
                &[
                    json!("assignment-1"),
                    json!("user-1"),
                    json!("company-2"),
                    json!("role-1"),
                ],
                &actor,
            )
            .is_err()
        );
        assert!(
            apply_actor(
                "talent_rd_assignment_version",
                &[
                    json!("assignment-1"),
                    json!("user-2"),
                    json!("company-1"),
                    json!("role-1"),
                ],
                &actor,
            )
            .is_err()
        );
        assert!(
            apply_actor(
                "talent_rd_scope_people_manage",
                &[
                    json!("assignment-1"),
                    json!("user-1"),
                    json!("role-1"),
                    json!("company-1"),
                    Value::Null,
                    Value::Null,
                ],
                &actor,
            )
            .is_err()
        );
        assert!(
            apply_actor(
                "talent_rd_scope_people_manage",
                &[
                    json!("assignment-1"),
                    json!("user-1"),
                    json!("role-1"),
                    json!("company-1"),
                    json!("branch-1"),
                    Value::Null,
                ],
                &actor,
            )
            .is_ok()
        );
        assert!(
            apply_actor(
                "talent_rd_candidate_source_image_file",
                &[json!("cand-1"), json!("company-1")],
                &actor,
            )
            .is_err()
        );
        assert!(OwnerReadActor::new("", "user-1", "assignment-1", "role-1", None, None).is_err());
        assert!(
            OwnerReadActor::new(
                "company-1",
                "user-1",
                "assignment-1",
                "role-1",
                Some(""),
                None
            )
            .is_err()
        );
    }
}

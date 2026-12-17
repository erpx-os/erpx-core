//! Pure typed-kind registry for every remaining native Manage ERPX write.
//! No IO, no SQL execution and no authority resolution happen here: this module
//! is the owner allow-list and arity fence. The owner adapter owns the SQL.
use erpx_platform_shared_server::public::BusinessError;

pub const ME_ATTACHMENT_VERSION_STEP: &str = "me_attachment_version_step";
pub const ME_COMMAND_RECEIPT: &str = "me_command_receipt";
pub const ME_BETA_FEEDBACK_INSERT: &str = "me_beta_feedback_insert";
pub const ME_BETA_MEMBERSHIP_DELETE: &str = "me_beta_membership_delete";
pub const ME_BETA_MEMBERSHIP_INSERT: &str = "me_beta_membership_insert";
pub const ME_BETA_INVITATION_INSERT: &str = "me_beta_invitation_insert";
pub const ME_BETA_INVITATION_ACCEPT: &str = "me_beta_invitation_accept";

/// (kind, exact positional arity). A request with any other kind or a
/// different value count is rejected before it reaches the adapter.
const KINDS: &[(&str, usize)] = &[
    (ME_ATTACHMENT_VERSION_STEP, 3),
    (ME_COMMAND_RECEIPT, 7),
    (ME_BETA_FEEDBACK_INSERT, 5),
    (ME_BETA_MEMBERSHIP_DELETE, 1),
    (ME_BETA_MEMBERSHIP_INSERT, 3),
    (ME_BETA_INVITATION_INSERT, 8),
    (ME_BETA_INVITATION_ACCEPT, 3),
];

pub const OWNER_READ_KINDS: &[(&str, usize)] = &[
    ("manage_rd_beta_policy_point_all", 1),
    ("manage_rd_beta_policy_point_member_limit", 1),
    ("manage_rd_beta_policy_point_branch_limit", 1),
    ("manage_rd_beta_policy_point_storage", 1),
    ("manage_rd_beta_bootstrap_binding", 0),
    ("manage_rd_beta_bootstrap_scope", 1),
    ("manage_rd_company_provisioning_attachment_owner", 2),
    ("manage_rd_slot_active", 1),
    ("manage_rd_invitation_by_token", 1),
    ("manage_rd_invitation_accepted_user", 1),
    ("manage_rd_company_provisioning_attachment_image", 2),
    ("manage_rd_beta_team_capacity", 2),
    ("manage_rd_beta_ai_usage", 4),
    ("manage_rd_attachment_current_plain", 19),
    ("manage_rd_attachment_current_hr", 23),
    ("manage_rd_attachment_current_authority", 25),
    ("manage_rd_attachment_current_authority_hr", 29),
    ("manage_rd_noop", 0),
    ("manage_lock_beta_policy_share", 0),
    ("manage_lock_company_provisioning_share_row_exclusive", 0),
    ("manage_guard_invitation_open", 3),
    ("manage_guard_company_provisioning_version", 3),
    ("manage_guard_beta_member_capacity", 2),
    ("manage_guard_beta_branch_capacity", 2),
];

pub fn supported(kind: &str) -> bool {
    KINDS.iter().any(|(name, _)| *name == kind)
}

pub fn validate(kind: &str, value_count: usize) -> Result<(), BusinessError> {
    let expected = KINDS
        .iter()
        .chain(OWNER_READ_KINDS.iter())
        .find(|(name, _)| *name == kind)
        .map(|(_, arity)| *arity)
        .ok_or_else(|| {
            BusinessError::invalid(
                "MANAGE_ERPX_OWNER_WRITE_INVALID",
                "Unsupported owner write kind.",
            )
        })?;
    if value_count != expected {
        return Err(BusinessError::invalid(
            "MANAGE_ERPX_OWNER_WRITE_INVALID",
            "Unexpected owner write value count.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allow_list_is_exact() {
        assert!(supported(ME_BETA_FEEDBACK_INSERT));
        assert!(!supported("unknown"));
        assert!(validate(ME_BETA_FEEDBACK_INSERT, 5).is_ok());
        assert!(validate(ME_BETA_FEEDBACK_INSERT, 4).is_err());
        assert!(validate("unknown", 5).is_err());
    }

    #[test]
    fn owner_read_kinds_validate_at_exact_arity() {
        assert_eq!(OWNER_READ_KINDS.len(), 24);
        for (kind, arity) in OWNER_READ_KINDS {
            assert!(validate(kind, *arity).is_ok(), "{kind}");
            assert!(validate(kind, arity + 1).is_err(), "{kind}");
        }
        assert!(!supported("manage_rd_beta_policy_point_all"));
        assert!(!supported("manage_lock_beta_policy_share"));
        assert!(!supported("manage_guard_invitation_open"));
    }
}

//! Bare legacy upload-create decisions, mirroring the retained TS
//! `POST /api/v1/holdings/[holdingSlug]/uploads` route: the exact owner
//! and media enums of its zod schema, and the `legacyAttachmentPolicy`
//! branch that turns one legacy owner/purpose pair into the attachment
//! set the route creates before reserving the file.
//!
//! Pure decisions only. The route's WorkContext resolution, target
//! write authorization (which also resolves the optional
//! `expectedVersion` against the current target version), the
//! `staff_task` dynamic task-state read, the read-only intake gate and
//! the `createAttachmentSet` + `reserveAttachmentFile` writes stay
//! composition duties behind the HTTP `create_bare_upload` seam; this
//! module mints no session, actor, scope, version or storage authority.
use crate::domain::attachment_legacy_policy::{LegacyCompletion, legacy_attachment_policy};
use erpx_platform_shared_server::public::BusinessError;

/// The retained route's exact `ownerType` enum (13 owners).
pub const BARE_UPLOAD_OWNER_TYPES: [&str; 13] = [
    "support_ticket",
    "employee_request",
    "leave_request",
    "expense_claim",
    "expense_payment",
    "invoice_payment",
    "staff_task",
    "social_draft",
    "holding_brand",
    "branch_brand",
    "company_storefront_brand",
    "quality_hold",
    "commerce_order_delivery",
];

/// The retained route's exact `mediaType` allowlist (7 types).
pub const BARE_UPLOAD_MEDIA_TYPES: [&str; 7] = [
    "image/jpeg",
    "image/png",
    "image/webp",
    "image/heic",
    "image/heif",
    "application/pdf",
    "text/csv",
];

/// One planned bare-upload set: the mapped purpose/component facts the
/// retained route passes to `createAttachmentSet`, plus how the upload
/// completes after its scan gate.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BareUploadPlan {
    pub purpose_key: &'static str,
    pub component_kind: &'static str,
    pub component_ref: String,
    pub completion: LegacyCompletion,
}

/// Plan one bare upload create. `task_state` is the composition-resolved
/// `staff_task` state (the retained `appUploadTaskState` read); it is
/// consulted only when the mapped component ref is null, exactly as the
/// retained route resolves `task:{state}` there and nowhere else.
pub fn plan_bare_upload_create(
    owner_type: &str,
    purpose: &str,
    task_state: Option<&str>,
) -> Result<BareUploadPlan, BusinessError> {
    let mapped = legacy_attachment_policy(owner_type, purpose).ok_or_else(|| {
        BusinessError::invalid(
            "ATTACHMENT_PURPOSE_UNSUPPORTED",
            "This legacy file purpose is not registered. Use an explicit attachment set and purpose.",
        )
    })?;
    let component_ref = match mapped.component_ref {
        Some(reference) => reference.to_owned(),
        None => task_state
            .map(|state| format!("task:{state}"))
            .ok_or_else(|| {
                BusinessError::invalid(
                    "ATTACHMENT_CONTEXT_UNSUPPORTED",
                    "This legacy file owner has no active domain binding context.",
                )
            })?,
    };
    Ok(BareUploadPlan {
        purpose_key: mapped.purpose_key,
        component_kind: mapped.component_kind,
        component_ref,
        completion: mapped.completion,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bare_upload_plan_maps_fixed_refs_exactly() {
        let plan = plan_bare_upload_create("expense_claim", "receipt", None).unwrap();
        assert_eq!(plan.purpose_key, "receipt");
        assert_eq!(plan.component_kind, "record");
        assert_eq!(plan.component_ref, "legacy-upload-adapter");
        assert_eq!(plan.completion, LegacyCompletion::StageForDomain);
        // The support alias normalizes to the internal-evidence purpose.
        let plan = plan_bare_upload_create("support_ticket", "support_evidence", None).unwrap();
        assert_eq!(plan.purpose_key, "internal_evidence");
        assert_eq!(plan.component_ref, "support-evidence:internal_evidence");
        // Brand publications keep their bind-immediately completion.
        let plan = plan_bare_upload_create("holding_brand", "primary", None).unwrap();
        assert_eq!(plan.component_kind, "publication");
        assert_eq!(plan.completion, LegacyCompletion::BindImmediately);
    }

    #[test]
    fn bare_upload_plan_resolves_staff_task_ref_from_task_state() {
        let plan = plan_bare_upload_create("staff_task", "evidence", Some("open")).unwrap();
        assert_eq!(plan.purpose_key, "task_evidence");
        assert_eq!(plan.component_kind, "action");
        assert_eq!(plan.component_ref, "task:open");
        // No active task context: the retained 422 context refusal.
        let error = plan_bare_upload_create("staff_task", "task_evidence", None).unwrap_err();
        assert_eq!(error.code, "ATTACHMENT_CONTEXT_UNSUPPORTED");
        assert_eq!(
            error.message,
            "This legacy file owner has no active domain binding context."
        );
    }

    #[test]
    fn bare_upload_plan_refuses_unmapped_purposes() {
        for (owner_type, purpose) in [
            ("expense_claim", "payment_slip"),
            ("support_ticket", "receipt"),
            ("project", "post_image"),
        ] {
            let error = plan_bare_upload_create(owner_type, purpose, Some("open")).unwrap_err();
            assert_eq!(error.code, "ATTACHMENT_PURPOSE_UNSUPPORTED", "{owner_type}");
            assert_eq!(
                error.message,
                "This legacy file purpose is not registered. Use an explicit attachment set and purpose."
            );
        }
    }

    #[test]
    fn bare_upload_enums_match_the_retained_schema() {
        assert_eq!(BARE_UPLOAD_OWNER_TYPES.len(), 13);
        assert!(BARE_UPLOAD_OWNER_TYPES.contains(&"staff_task"));
        assert!(BARE_UPLOAD_OWNER_TYPES.contains(&"commerce_order_delivery"));
        assert_eq!(BARE_UPLOAD_MEDIA_TYPES.len(), 7);
        assert!(BARE_UPLOAD_MEDIA_TYPES.contains(&"text/csv"));
        assert!(!BARE_UPLOAD_MEDIA_TYPES.contains(&"image/gif"));
    }
}

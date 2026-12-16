//! Rust port of the retained legacy compatibility mapping
//! (`domain/attachments/legacy-policy.ts`, `legacyAttachmentPolicy`) plus the
//! bare-upload compatibility-context check from the retained
//! `PUT /uploads/{id}/content` route and the Stage-1 starter-owner gate
//! (`.scratch/dev/oc-lanes/oc27-uploads-design.md` Slice A/B).
//!
//! The mapping is intentionally exact: one-release aliases only, never
//! widened. Unmapped owner/purpose pairs return `None` and the caller fails
//! closed with 409 `ATTACHMENT_COMPATIBILITY_CONTEXT_CHANGED`.

/// How a legacy compatibility upload completes after the scan gate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LegacyCompletion {
    /// Bind immediately inside the domain command (Slice C; not Stage 1).
    BindImmediately,
    /// Stage the scanned source for the domain command to bind later.
    StageForDomain,
}

/// One exact legacy alias row. Mirrors TS `LegacyAttachmentPolicy`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LegacyAttachmentPolicy {
    pub purpose_key: &'static str,
    pub component_kind: &'static str,
    pub component_ref: Option<&'static str>,
    pub completion: LegacyCompletion,
}

const STAGE: LegacyCompletion = LegacyCompletion::StageForDomain;
const BIND: LegacyCompletion = LegacyCompletion::BindImmediately;
const ADAPTER: &str = "legacy-upload-adapter";

fn policy(
    purpose_key: &'static str,
    component_kind: &'static str,
    component_ref: Option<&'static str>,
    completion: LegacyCompletion,
) -> LegacyAttachmentPolicy {
    LegacyAttachmentPolicy {
        purpose_key,
        component_kind,
        component_ref,
        completion,
    }
}

/// Exact port of TS `legacyAttachmentPolicy(ownerType, purpose)`.
pub fn legacy_attachment_policy(owner_type: &str, purpose: &str) -> Option<LegacyAttachmentPolicy> {
    Some(match (owner_type, purpose) {
        ("support_ticket", "support_evidence" | "internal_evidence") => policy(
            "internal_evidence",
            "action",
            Some("support-evidence:internal_evidence"),
            STAGE,
        ),
        ("support_ticket", "customer_shareable") => policy(
            "customer_shareable",
            "action",
            Some("support-evidence:customer_shareable"),
            STAGE,
        ),
        ("employee_request", "request_evidence") => {
            policy("request_evidence", "action", Some(ADAPTER), BIND)
        }
        ("employee_request", "it_request_evidence") => {
            policy("it_request_evidence", "action", Some(ADAPTER), BIND)
        }
        ("employee_request", "fulfillment") => policy("fulfillment", "action", Some(ADAPTER), BIND),
        ("leave_request", "medical_certificate") => policy(
            "medical_certificate",
            "record",
            Some("leave-evidence:medical_certificate"),
            STAGE,
        ),
        ("leave_request", "leave_supporting_photo" | "evidence") => policy(
            "leave_supporting_photo",
            "record",
            Some("leave-evidence:leave_supporting_photo"),
            STAGE,
        ),
        ("expense_claim", "receipt") => policy("receipt", "record", Some(ADAPTER), STAGE),
        ("expense_claim", "merchant_receipt") => {
            policy("merchant_receipt", "record", Some(ADAPTER), STAGE)
        }
        ("expense_claim", "supporting_document") => {
            policy("supporting_document", "record", Some(ADAPTER), STAGE)
        }
        ("expense_payment", "payment_slip") => {
            policy("payment_slip", "action", Some(ADAPTER), STAGE)
        }
        ("invoice_payment", "payment_slip" | "bank_payment_slip") => {
            policy("payment_slip", "action", Some(ADAPTER), STAGE)
        }
        ("staff_task", "task_evidence" | "evidence") => {
            policy("task_evidence", "action", None, STAGE)
        }
        ("social_draft", "post_image" | "post-image") => {
            policy("post_image", "record", Some(ADAPTER), BIND)
        }
        ("quality_hold", "quality_inspection_evidence") => policy(
            "quality_inspection_evidence",
            "action",
            Some("inspection"),
            STAGE,
        ),
        ("commerce_order_delivery", "proof_of_delivery") => {
            policy("proof_of_delivery", "action", Some("delivery"), STAGE)
        }
        ("holding_brand" | "branch_brand", "primary") => {
            policy("primary", "publication", Some(ADAPTER), BIND)
        }
        ("holding_brand" | "branch_brand", "inverse") => {
            policy("inverse", "publication", Some(ADAPTER), BIND)
        }
        ("company_storefront_brand", "logo") => policy("logo", "publication", Some(ADAPTER), BIND),
        _ => return None,
    })
}

/// The retained bare-route context check (route lines 109-123): the mapped
/// purpose/component must equal the reservation's, with the `staff_task`
/// special case that a null mapped ref accepts any `task:`-prefixed ref.
pub fn legacy_context_matches(
    mapped: &LegacyAttachmentPolicy,
    owner_type: &str,
    purpose_key: &str,
    component_kind: &str,
    component_ref: Option<&str>,
) -> bool {
    if mapped.purpose_key != purpose_key || mapped.component_kind != component_kind {
        return false;
    }
    match mapped.component_ref {
        None => {
            owner_type == "staff_task"
                && component_ref.is_some_and(|value| value.starts_with("task:"))
        }
        Some(expected) => component_ref == Some(expected),
    }
}

/// Brand publication targets with a `publication` component (TS
/// `isBrandPublicationTarget` intersected with the component check).
pub fn is_brand_publication(owner_type: &str, component_kind: &str) -> bool {
    component_kind == "publication"
        && matches!(
            owner_type,
            "holding_brand" | "branch_brand" | "company_storefront_brand"
        )
}

/// Stage-1 starter owners for the generic Rust upload path (design Slice A):
/// every generic owner except the deferred branches —
/// `leave_request` (row-lock ordering), the finance-version targets
/// `invoice_payment`/`supplier_bill` (bind port), `publication`-component
/// brand sets (Slice C), and the owners with their own native branches
/// (`project`, `support_ticket`, `field_service_visit`). Deferred owners
/// stay on the retained TS handler in this stage.
pub fn is_generic_upload_starter(owner_type: &str, component_kind: &str) -> bool {
    !matches!(
        owner_type,
        "leave_request"
            | "invoice_payment"
            | "supplier_bill"
            | "project"
            | "support_ticket"
            | "field_service_visit"
    ) && !is_brand_publication(owner_type, component_kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upload_legacy_policy_table_matches_retained_ts() {
        let stage = LegacyCompletion::StageForDomain;
        let bind = LegacyCompletion::BindImmediately;
        let cases: &[((&str, &str), LegacyAttachmentPolicy)] = &[
            (
                ("support_ticket", "support_evidence"),
                policy(
                    "internal_evidence",
                    "action",
                    Some("support-evidence:internal_evidence"),
                    stage,
                ),
            ),
            (
                ("support_ticket", "internal_evidence"),
                policy(
                    "internal_evidence",
                    "action",
                    Some("support-evidence:internal_evidence"),
                    stage,
                ),
            ),
            (
                ("support_ticket", "customer_shareable"),
                policy(
                    "customer_shareable",
                    "action",
                    Some("support-evidence:customer_shareable"),
                    stage,
                ),
            ),
            (
                ("employee_request", "request_evidence"),
                policy("request_evidence", "action", Some(ADAPTER), bind),
            ),
            (
                ("employee_request", "it_request_evidence"),
                policy("it_request_evidence", "action", Some(ADAPTER), bind),
            ),
            (
                ("employee_request", "fulfillment"),
                policy("fulfillment", "action", Some(ADAPTER), bind),
            ),
            (
                ("leave_request", "medical_certificate"),
                policy(
                    "medical_certificate",
                    "record",
                    Some("leave-evidence:medical_certificate"),
                    stage,
                ),
            ),
            (
                ("leave_request", "evidence"),
                policy(
                    "leave_supporting_photo",
                    "record",
                    Some("leave-evidence:leave_supporting_photo"),
                    stage,
                ),
            ),
            (
                ("expense_claim", "receipt"),
                policy("receipt", "record", Some(ADAPTER), stage),
            ),
            (
                ("expense_claim", "merchant_receipt"),
                policy("merchant_receipt", "record", Some(ADAPTER), stage),
            ),
            (
                ("expense_payment", "payment_slip"),
                policy("payment_slip", "action", Some(ADAPTER), stage),
            ),
            (
                ("invoice_payment", "bank_payment_slip"),
                policy("payment_slip", "action", Some(ADAPTER), stage),
            ),
            (
                ("staff_task", "evidence"),
                policy("task_evidence", "action", None, stage),
            ),
            (
                ("social_draft", "post-image"),
                policy("post_image", "record", Some(ADAPTER), bind),
            ),
            (
                ("quality_hold", "quality_inspection_evidence"),
                policy(
                    "quality_inspection_evidence",
                    "action",
                    Some("inspection"),
                    stage,
                ),
            ),
            (
                ("commerce_order_delivery", "proof_of_delivery"),
                policy("proof_of_delivery", "action", Some("delivery"), stage),
            ),
            (
                ("holding_brand", "inverse"),
                policy("inverse", "publication", Some(ADAPTER), bind),
            ),
            (
                ("branch_brand", "primary"),
                policy("primary", "publication", Some(ADAPTER), bind),
            ),
            (
                ("company_storefront_brand", "logo"),
                policy("logo", "publication", Some(ADAPTER), bind),
            ),
        ];
        for ((owner, purpose), expected) in cases {
            assert_eq!(
                legacy_attachment_policy(owner, purpose),
                Some(*expected),
                "{owner}/{purpose}"
            );
        }
    }

    #[test]
    fn upload_legacy_policy_rejects_unmapped_pairs() {
        for (owner, purpose) in [
            ("support_ticket", "receipt"),
            ("employee_request", "evidence"),
            ("leave_request", "receipt"),
            ("expense_claim", "payment_slip"),
            ("invoice_payment", "receipt"),
            ("staff_task", "receipt"),
            ("holding_brand", "logo"),
            ("company_storefront_brand", "primary"),
            ("project", "post_image"),
            ("", "receipt"),
        ] {
            assert_eq!(
                legacy_attachment_policy(owner, purpose),
                None,
                "{owner}/{purpose}"
            );
        }
    }

    #[test]
    fn upload_compatibility_context_staff_task_special_case() {
        let mapped = legacy_attachment_policy("staff_task", "evidence").unwrap();
        // Null mapped ref: only staff_task with a task:-prefixed ref matches.
        assert!(legacy_context_matches(
            &mapped,
            "staff_task",
            "task_evidence",
            "action",
            Some("task:task-1")
        ));
        assert!(!legacy_context_matches(
            &mapped,
            "staff_task",
            "task_evidence",
            "action",
            Some("other:task-1")
        ));
        assert!(!legacy_context_matches(
            &mapped,
            "staff_task",
            "task_evidence",
            "action",
            None
        ));
        assert!(!legacy_context_matches(
            &mapped,
            "expense_claim",
            "task_evidence",
            "action",
            Some("task:task-1")
        ));
        // Purpose/component drift never matches.
        assert!(!legacy_context_matches(
            &mapped,
            "staff_task",
            "evidence",
            "action",
            Some("task:task-1")
        ));
        assert!(!legacy_context_matches(
            &mapped,
            "staff_task",
            "task_evidence",
            "record",
            Some("task:task-1")
        ));
        // Non-null mapped ref must equal the reservation ref exactly.
        let mapped = legacy_attachment_policy("expense_claim", "receipt").unwrap();
        assert!(legacy_context_matches(
            &mapped,
            "expense_claim",
            "receipt",
            "record",
            Some(ADAPTER)
        ));
        assert!(!legacy_context_matches(
            &mapped,
            "expense_claim",
            "receipt",
            "record",
            None
        ));
    }

    #[test]
    fn upload_starter_gate_excludes_deferred_owners() {
        for (owner, component) in [
            ("expense_claim", "record"),
            ("expense_payment", "action"),
            ("staff_task", "action"),
            ("quality_hold", "action"),
            ("commerce_order_delivery", "action"),
            ("employee_request", "action"),
            ("social_draft", "record"),
            ("holding_brand", "record"),
        ] {
            assert!(
                is_generic_upload_starter(owner, component),
                "{owner}/{component}"
            );
        }
        for (owner, component) in [
            ("leave_request", "record"),
            ("invoice_payment", "action"),
            ("supplier_bill", "record"),
            ("project", "record"),
            ("support_ticket", "action"),
            ("field_service_visit", "record"),
            ("holding_brand", "publication"),
            ("branch_brand", "publication"),
            ("company_storefront_brand", "publication"),
        ] {
            assert!(
                !is_generic_upload_starter(owner, component),
                "{owner}/{component}"
            );
        }
        assert!(is_brand_publication("holding_brand", "publication"));
        assert!(!is_brand_publication("holding_brand", "record"));
        assert!(!is_brand_publication("expense_claim", "publication"));
    }
}

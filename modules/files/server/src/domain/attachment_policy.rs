//! Rust port of the retained TypeScript attachment policy registry
//! (`domain/attachments/policy.ts` plus the sensitive, portal-collaboration,
//! finance-operations and remaining-operational tables it spreads, in that
//! order) and of `attachmentRetentionSnapshot` / `attachmentPolicy`
//! (`application/attachments/policy.ts`).
//!
//! Every row is data mirrored from those tables: version 1, the TS defaults
//! (`documents` media set, 10 files, 10 MiB, zero required count) and the
//! per-table classification defaults (seeds `internal`, sensitive
//! `restricted`, finance-operations `confidential`, remaining-operational
//! `internal`). Lookup is the TS `find`: the first row whose target type,
//! purpose key and component kinds match. An unregistered triple fails
//! closed with 422 `ATTACHMENT_POLICY_UNKNOWN`; an unknown retention key
//! fails closed with 422 `ATTACHMENT_RETENTION_POLICY_UNKNOWN`. Nothing is
//! wildcarded.
use erpx_platform_shared_server::public::BusinessError;

mod operational;
mod seeds;
mod sensitive_portal;

const DOCUMENTS: &[&str] = &[
    "image/jpeg",
    "image/png",
    "image/webp",
    "image/heic",
    "image/heif",
    "application/pdf",
];
const IMAGES: &[&str] = &[
    "image/jpeg",
    "image/png",
    "image/webp",
    "image/heic",
    "image/heif",
];

/// One registered attachment purpose. Mirrors TS `AttachmentPolicy`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AttachmentPolicy {
    pub target_type: &'static str,
    pub purpose_key: &'static str,
    pub version: i64,
    pub component_kinds: &'static [&'static str],
    pub media_types: &'static [&'static str],
    pub max_files: i64,
    pub max_bytes: i64,
    pub required_count: i64,
    pub classification: &'static str,
    pub retention_policy_key: Option<&'static str>,
    pub publication: bool,
    pub portal_upload: bool,
}

/// Resolved retention revision for one policy. Mirrors the TS snapshot:
/// no key means every field is null; `legal-managed` is version 1,
/// `retainUntil` null, destruction mode `review`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AttachmentRetentionSnapshot {
    pub key: Option<&'static str>,
    pub version: Option<i64>,
    pub retain_until: Option<i64>,
    pub destruction_mode: Option<&'static str>,
}

pub fn attachment_policy(
    target_type: &str,
    purpose_key: &str,
    component_kind: &str,
) -> Result<&'static AttachmentPolicy, BusinessError> {
    ATTACHMENT_POLICY_REGISTRY
        .iter()
        .find(|policy| {
            policy.target_type == target_type
                && policy.purpose_key == purpose_key
                && policy.component_kinds.contains(&component_kind)
        })
        .ok_or_else(|| {
            BusinessError::invalid(
                "ATTACHMENT_POLICY_UNKNOWN",
                "This file purpose is not registered for the selected record and context.",
            )
        })
}

pub fn attachment_retention_snapshot(
    policy: &AttachmentPolicy,
) -> Result<AttachmentRetentionSnapshot, BusinessError> {
    let Some(key) = policy.retention_policy_key else {
        return Ok(AttachmentRetentionSnapshot {
            key: None,
            version: None,
            retain_until: None,
            destruction_mode: None,
        });
    };
    if key != "legal-managed" {
        return Err(BusinessError::invalid(
            "ATTACHMENT_RETENTION_POLICY_UNKNOWN",
            "This file purpose has no approved retention policy revision.",
        ));
    }
    Ok(AttachmentRetentionSnapshot {
        key: Some(key),
        version: Some(1),
        retain_until: None,
        destruction_mode: Some("review"),
    })
}

pub static ATTACHMENT_POLICY_REGISTRY: &[AttachmentPolicy] = &REGISTRY;

static REGISTRY: [AttachmentPolicy; 222] = {
    let mut registry = [AttachmentPolicy {
        target_type: "",
        purpose_key: "",
        version: 0,
        component_kinds: &[],
        media_types: &[],
        max_files: 0,
        max_bytes: 0,
        required_count: 0,
        classification: "",
        retention_policy_key: None,
        publication: false,
        portal_upload: false,
    }; 222];
    let mut i = 0;
    let mut j = 0;
    while j < seeds::SEEDS.len() {
        registry[i] = seeds::SEEDS[j];
        i += 1;
        j += 1;
    }
    j = 0;
    while j < sensitive_portal::SENSITIVE.len() {
        registry[i] = sensitive_portal::SENSITIVE[j];
        i += 1;
        j += 1;
    }
    j = 0;
    while j < sensitive_portal::PORTAL.len() {
        registry[i] = sensitive_portal::PORTAL[j];
        i += 1;
        j += 1;
    }
    j = 0;
    while j < operational::FINANCE.len() {
        registry[i] = operational::FINANCE[j];
        i += 1;
        j += 1;
    }
    j = 0;
    while j < operational::REMAINING.len() {
        registry[i] = operational::REMAINING[j];
        i += 1;
        j += 1;
    }
    registry
};

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn registry_covers_the_retained_tables() {
        // 102 seeds + 27 sensitive + 4 portal + 60 finance + 29 remaining.
        assert_eq!(ATTACHMENT_POLICY_REGISTRY.len(), 222);
        let targets: BTreeSet<_> = ATTACHMENT_POLICY_REGISTRY
            .iter()
            .map(|policy| policy.target_type)
            .collect();
        assert_eq!(targets.len(), 111);
    }

    #[test]
    fn lookup_is_first_match_and_fail_closed() {
        let legal = attachment_policy("legal_item", "legal_document", "record").unwrap();
        assert_eq!(legal.classification, "restricted");
        assert_eq!(legal.retention_policy_key, Some("legal-managed"));
        let snapshot = attachment_retention_snapshot(legal).unwrap();
        assert_eq!(snapshot.version, Some(1));
        assert_eq!(snapshot.retain_until, None);
        assert_eq!(snapshot.destruction_mode, Some("review"));

        let unknown = attachment_policy("legal_item", "legal_document", "action").unwrap_err();
        assert_eq!(unknown.code, "ATTACHMENT_POLICY_UNKNOWN");

        let brand = attachment_policy("holding_brand", "primary", "publication").unwrap();
        assert_eq!(
            (brand.max_files, brand.max_bytes, brand.publication),
            (1, 2 * 1024 * 1024, true)
        );

        let tax = attachment_policy("finance_tax_identity", "signer_signature", "record").unwrap();
        assert_eq!(
            (tax.max_files, tax.required_count, tax.classification),
            (1, 1, "restricted")
        );

        let none = attachment_retention_snapshot(
            attachment_policy("product", "product_image", "record").unwrap(),
        )
        .unwrap();
        assert_eq!(
            (none.key, none.version, none.destruction_mode),
            (None, None, None)
        );
    }
}

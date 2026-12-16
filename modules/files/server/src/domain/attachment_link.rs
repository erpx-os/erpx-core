//! Pure domain facts for the generic native attachment link reuse.
//!
//! Mirrors retained TS `linkExistingAttachment`
//! (`application/attachments/service.ts`): the classification rank, the
//! media assertion, the persisted `link.reused` audit payload and the
//! stable reuse-event identity, with no database or HTTP access.
use crate::domain::attachment_policy::AttachmentPolicy;
use erpx_platform_shared_server::public::BusinessError;
use sha2::{Digest, Sha256};

/// One exact link request after transport validation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LinkExistingInput {
    pub source_link_id: String,
    pub caption: Option<String>,
}

/// The `RD_FILES_LINK_SOURCE_STATE` row: the source link, its owning set
/// and the joined clean source attachment facts.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceLinkRow {
    pub company_id: String,
    pub target_type: String,
    pub target_id: String,
    pub component_kind: String,
    pub purpose_key: String,
    pub classification: String,
    pub audience_json: Option<String>,
    pub state: String,
    pub attachment_id: String,
    pub source_state: String,
    pub media_type: String,
    pub bytes: i64,
}

/// The `RD_FILES_LINK_CAPTION` prior-link row used by the replay check.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PriorLinkRow {
    pub set_id: String,
    pub attachment_id: Option<String>,
    pub caption: Option<String>,
}

/// The target `attachment_sets` row columns the reuse flow reads,
/// including the persisted `audience_json` the audit payload embeds.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LinkTargetSetRow {
    pub id: String,
    pub company_id: String,
    pub target_type: String,
    pub target_id: String,
    pub component_kind: String,
    pub component_ref: Option<String>,
    pub purpose_key: String,
    pub expected_target_version: i64,
    pub classification: String,
    pub audience_json: Option<String>,
    pub max_files: i64,
    pub state: String,
}

/// The result of one successful reuse, mirroring the TS return shape.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LinkExistingResult {
    pub attachment_link_id: String,
    pub source_id: String,
}

/// TS `classificationRank`: public < internal < confidential < restricted.
/// Unknown persisted classifications rank as the most sensitive value
/// would be a fail-open invention; retained rows only carry these four.
pub fn classification_rank(classification: &str) -> Option<i64> {
    match classification {
        "public" => Some(0),
        "internal" => Some(1),
        "confidential" => Some(2),
        "restricted" => Some(3),
        _ => None,
    }
}

/// TS `assertAttachmentMedia` (`application/attachments/policy.ts`).
pub fn assert_attachment_media(
    policy: &AttachmentPolicy,
    media_type: &str,
    bytes: i64,
) -> Result<(), BusinessError> {
    if !policy.media_types.contains(&media_type) {
        return Err(BusinessError::invalid(
            "ATTACHMENT_MEDIA_TYPE",
            "This file type is not allowed for the selected purpose.",
        ));
    }
    if bytes < 1 || bytes > policy.max_bytes {
        // `BusinessError` messages are `&'static str`; the registry only
        // carries 2 MiB and 10 MiB ceilings, matching the TS interpolation.
        let message = match policy.max_bytes / 1024 / 1024 {
            2 => "Files for this purpose must be at most 2 MiB.",
            10 => "Files for this purpose must be at most 10 MiB.",
            _ => "Files for this purpose must be at most 10 MiB.",
        };
        return Err(BusinessError::invalid("ATTACHMENT_SIZE", message));
    }
    Ok(())
}

fn safe_json_string(value: &str) -> String {
    serde_json::to_string(value)
        .expect("a string always serializes")
        .replace('<', "\\u003c")
}

fn audience_value(row_audience: Option<&str>) -> String {
    // Retained rows persist a JSON object; embed it verbatim, else `null`
    // exactly as `JSON.stringify` would emit the parsed column.
    match row_audience {
        Some(raw) if serde_json::from_str::<serde_json::Value>(raw).is_ok() => raw.to_owned(),
        _ => "null".to_owned(),
    }
}

/// TS `safeJson(audit)` persisted on the `link.reused` event, in the same
/// insertion order `JSON.stringify` produced.
#[allow(clippy::too_many_arguments)]
pub fn reuse_audit_json(
    source_link_id: &str,
    cross_record: bool,
    source: &SourceLinkRow,
    target_type: &str,
    target_id: &str,
    target_purpose_key: &str,
    target_component_kind: &str,
    target_classification: &str,
    target_audience_json: Option<&str>,
    classification_widened: bool,
) -> String {
    let added_owner = if cross_record {
        format!(
            "{{\"targetType\":{},\"targetId\":{}}}",
            safe_json_string(target_type),
            safe_json_string(target_id)
        )
    } else {
        "null".to_owned()
    };
    format!(
        "{{\"sourceLinkId\":{},\"crossRecord\":{},\"source\":{{\"targetType\":{},\"targetId\":{},\"purposeKey\":{},\"componentKind\":{},\"classification\":{},\"audienceJson\":{}}},\"destination\":{{\"targetType\":{},\"targetId\":{},\"purposeKey\":{},\"componentKind\":{},\"classification\":{},\"audienceJson\":{}}},\"audienceExpansion\":{{\"occurred\":{},\"classificationWidened\":{},\"addedOwner\":{}}}}}",
        safe_json_string(source_link_id),
        cross_record,
        safe_json_string(&source.target_type),
        safe_json_string(&source.target_id),
        safe_json_string(&source.purpose_key),
        safe_json_string(&source.component_kind),
        safe_json_string(&source.classification),
        audience_value(source.audience_json.as_deref()),
        safe_json_string(target_type),
        safe_json_string(target_id),
        safe_json_string(target_purpose_key),
        safe_json_string(target_component_kind),
        safe_json_string(target_classification),
        audience_value(target_audience_json),
        cross_record,
        classification_widened,
        added_owner,
    )
}

/// TS `attachment-reuse-${hash(companyId \0 idempotencyKey).slice(0, 32)}`.
pub fn reuse_event_id(company_id: &str, idempotency_key: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(company_id.as_bytes());
    hasher.update([0u8]);
    hasher.update(idempotency_key.as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(32);
    for byte in digest.iter().take(16) {
        hex.push_str(&format!("{byte:02x}"));
    }
    format!("attachment-reuse-{hex}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::attachment_policy::attachment_policy;

    #[test]
    fn ranks_follow_the_retained_order() {
        assert_eq!(classification_rank("public"), Some(0));
        assert_eq!(classification_rank("internal"), Some(1));
        assert_eq!(classification_rank("confidential"), Some(2));
        assert_eq!(classification_rank("restricted"), Some(3));
        assert_eq!(classification_rank("secret"), None);
    }

    #[test]
    fn media_assertion_rejects_type_then_size() {
        let policy = attachment_policy("product", "product_image", "record").unwrap();
        assert!(assert_attachment_media(policy, "image/jpeg", 10).is_ok());
        let error = assert_attachment_media(policy, "text/plain", 10).unwrap_err();
        assert_eq!(error.code, "ATTACHMENT_MEDIA_TYPE");
        let error = assert_attachment_media(policy, "image/jpeg", 0).unwrap_err();
        assert_eq!(error.code, "ATTACHMENT_SIZE");
        assert!(
            error
                .message
                .starts_with("Files for this purpose must be at most ")
        );
    }

    fn source() -> SourceLinkRow {
        SourceLinkRow {
            company_id: "co-1".into(),
            target_type: "product".into(),
            target_id: "prod-1".into(),
            component_kind: "record".into(),
            purpose_key: "product_image".into(),
            classification: "internal".into(),
            audience_json: Some("{\"classification\":\"internal\",\"policyVersion\":1}".into()),
            state: "bound".into(),
            attachment_id: "att-1".into(),
            source_state: "available".into(),
            media_type: "image/jpeg".into(),
            bytes: 100,
        }
    }

    #[test]
    fn audit_payload_keeps_retained_key_order_and_escapes() {
        let payload = reuse_audit_json(
            "link<1",
            true,
            &source(),
            "product",
            "prod-2",
            "product_image",
            "record",
            "confidential",
            Some("{\"classification\":\"confidential\",\"policyVersion\":1}"),
            false,
        );
        assert_eq!(
            payload,
            "{\"sourceLinkId\":\"link\\u003c1\",\"crossRecord\":true,\"source\":{\"targetType\":\"product\",\"targetId\":\"prod-1\",\"purposeKey\":\"product_image\",\"componentKind\":\"record\",\"classification\":\"internal\",\"audienceJson\":{\"classification\":\"internal\",\"policyVersion\":1}},\"destination\":{\"targetType\":\"product\",\"targetId\":\"prod-2\",\"purposeKey\":\"product_image\",\"componentKind\":\"record\",\"classification\":\"confidential\",\"audienceJson\":{\"classification\":\"confidential\",\"policyVersion\":1}},\"audienceExpansion\":{\"occurred\":true,\"classificationWidened\":false,\"addedOwner\":{\"targetType\":\"product\",\"targetId\":\"prod-2\"}}}"
        );
    }

    #[test]
    fn reuse_event_id_matches_the_two_field_hash_recipe() {
        // sha256("co-1\0key-1") first 32 hex chars, computed independently.
        assert_eq!(
            reuse_event_id("co-1", "key-1"),
            "attachment-reuse-b02e3fa3033decff6800bfbd95e3c78c"
        );
    }
}

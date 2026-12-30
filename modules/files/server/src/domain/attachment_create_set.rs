//! Pure domain facts for the generic attachment-set create.
//!
//! Mirrors the retained TS application (`application/attachments/service.ts`
//! `createAttachmentSet`, `stableId`, `safeJson`, `setDto`/`linkDto`) with no
//! database or HTTP access: the stable set identity, the recorded-set field
//! comparison, the persisted JSON payloads and the exact DTO shaping.
use crate::domain::attachment_read::{AttachmentLinkView, AttachmentSetView, js_trim};
use sha2::{Digest, Sha256};

/// One exact create request after transport validation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CreateAttachmentSetInput {
    pub target_type: String,
    pub target_id: String,
    pub component_kind: String,
    pub component_ref: Option<String>,
    pub purpose_key: String,
    pub expected_target_version: i64,
}

/// Scanner/preview intake readiness for the effective environment.
/// Composition computes this from the retained probes (ClamAV ping and
/// signature age, preview tool executables); the use case only applies the
/// TS `requireScannerReady` verdict.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AttachmentIntakeReadiness {
    pub enabled: bool,
    pub ready: bool,
    pub preview_ready: bool,
}

/// The `attachment_sets` row columns the create flow compares and returns.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AttachmentSetRow {
    pub id: String,
    pub company_id: String,
    pub target_type: String,
    pub target_id: String,
    pub component_kind: String,
    pub component_ref: Option<String>,
    pub purpose_key: String,
    pub expected_target_version: i64,
    pub policy_version: i64,
    pub classification: String,
    pub required_count: i64,
    pub max_files: i64,
    pub state: String,
    pub created_at: i64,
    pub updated_at: i64,
}

/// One `RD_FILES_SET_LINK_ROWS` row (`attachment_links` plus the joined
/// attachment and pending upload-intent presentation columns).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AttachmentLinkRow {
    pub id: String,
    pub attachment_id: Option<String>,
    pub caption: Option<String>,
    pub state: String,
    pub created_at: i64,
    pub expires_at: i64,
    pub bound_at: Option<i64>,
    pub original_name: Option<String>,
    pub intent_original_name: Option<String>,
    pub media_type: Option<String>,
    pub intent_media_type: Option<String>,
    pub bytes: Option<i64>,
    pub declared_bytes: Option<i64>,
    pub source_state: Option<String>,
    pub preview_object_key: Option<String>,
}

/// TS `stableId(prefix, actor, key)`: `<prefix>-` plus the first 32 hex
/// characters of the SHA-256 of `companyId \0 userId \0 key`, where `\0` is
/// the single NUL byte between each field. Byte-exact with the retained
/// adapter hash (`createHash("sha256").update(value).digest("hex")`).
pub fn stable_id(prefix: &str, company_id: &str, user_id: &str, key: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(company_id.as_bytes());
    hasher.update([0u8]);
    hasher.update(user_id.as_bytes());
    hasher.update([0u8]);
    hasher.update(key.as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(32);
    for byte in digest.iter().take(16) {
        hex.push_str(&format!("{byte:02x}"));
    }
    format!("{prefix}-{hex}")
}

/// TS `input.componentRef?.trim() || null` with the exact ECMAScript trim set.
pub fn normalized_component_ref(value: Option<&str>) -> Option<String> {
    value
        .map(js_trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

pub fn js_length(value: &str) -> usize {
    value.chars().count()
}

/// The recorded-set comparison shared by the pre-lock replay, the locked
/// prior check and the retained TS field list. The compatibility flag is
/// the persisted `set.created` event's `compatibilityAdapter` value.
pub fn matches_recorded(
    row: &AttachmentSetRow,
    input: &CreateAttachmentSetInput,
    component_ref: Option<&str>,
    recorded_compatibility: bool,
    compatibility_adapter: bool,
) -> bool {
    row.target_type == input.target_type
        && row.target_id == input.target_id
        && row.component_kind == input.component_kind
        && row.component_ref.as_deref() == component_ref
        && row.purpose_key == input.purpose_key
        && row.expected_target_version == input.expected_target_version
        && recorded_compatibility == compatibility_adapter
}

fn safe_json_string(value: &str) -> String {
    serde_json::to_string(value)
        .expect("a string always serializes")
        .replace('<', "\\u003c")
}

/// TS `safeJson({classification, policyVersion})` persisted as `audience_json`.
pub fn audience_json(classification: &str, policy_version: i64) -> String {
    format!(
        "{{\"classification\":{},\"policyVersion\":{}}}",
        safe_json_string(classification),
        policy_version
    )
}

/// TS `safeJson({targetType, targetId, purposeKey, expectedTargetVersion,
/// compatibilityAdapter})` persisted on the `set.created` event, in the
/// same insertion order `JSON.stringify` produced.
pub fn set_created_details(
    input: &CreateAttachmentSetInput,
    compatibility_adapter: bool,
) -> String {
    format!(
        "{{\"targetType\":{},\"targetId\":{},\"purposeKey\":{},\"expectedTargetVersion\":{},\"compatibilityAdapter\":{}}}",
        safe_json_string(&input.target_type),
        safe_json_string(&input.target_id),
        safe_json_string(&input.purpose_key),
        input.expected_target_version,
        compatibility_adapter
    )
}

/// TS `linkDto` over `setLinks` output: the joined attachment name/type win,
/// then the pending intent's, then the fixed fallbacks.
pub fn link_view(row: AttachmentLinkRow) -> AttachmentLinkView {
    AttachmentLinkView {
        id: row.id,
        source_id: row.attachment_id,
        filename: row
            .original_name
            .or(row.intent_original_name)
            .unwrap_or_else(|| "file".to_owned()),
        media_type: row
            .media_type
            .or(row.intent_media_type)
            .unwrap_or_else(|| "application/octet-stream".to_owned()),
        bytes: row.bytes.or(row.declared_bytes),
        source_state: row.source_state,
        link_state: row.state,
        caption: row.caption,
        preview_available: row.preview_object_key.is_some(),
        created_at: row.created_at,
        expires_at: row.expires_at,
        bound_at: row.bound_at,
    }
}

/// TS `setDto`: `sanitizationAttested` is present only for the five retained
/// sanitized-evidence targets, and is the attestation-event existence fact.
pub fn set_view(
    row: AttachmentSetRow,
    links: Vec<AttachmentLinkRow>,
    sanitization_attested: Option<bool>,
) -> AttachmentSetView {
    AttachmentSetView {
        id: row.id,
        target_type: row.target_type,
        target_id: row.target_id,
        component_kind: row.component_kind,
        component_ref: row.component_ref,
        purpose_key: row.purpose_key,
        expected_target_version: row.expected_target_version,
        policy_version: row.policy_version,
        classification: row.classification,
        required_count: row.required_count,
        max_files: row.max_files,
        state: row.state,
        created_at: row.created_at,
        updated_at: row.updated_at,
        sanitization_attested,
        links: links.into_iter().map(link_view).collect(),
    }
}

/// The five retained sanitized-evidence targets
/// (`requiresSanitizedEvidenceAttestation`).
pub fn requires_sanitization_attestation(target_type: &str) -> bool {
    matches!(
        target_type,
        "iam_review"
            | "iam_migration"
            | "company_release_acceptance"
            | "people_provision_operation"
            | "company_provisioning"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input() -> CreateAttachmentSetInput {
        CreateAttachmentSetInput {
            target_type: "product".into(),
            target_id: "prod-1".into(),
            component_kind: "record".into(),
            component_ref: Some(" ctx ".into()),
            purpose_key: "product_image".into(),
            expected_target_version: 3,
        }
    }

    #[test]
    fn stable_id_matches_the_retained_sha256_recipe() {
        // sha256("co-1\0user-1\0key-1") first 32 hex chars, computed
        // independently of this implementation.
        assert_eq!(
            stable_id("attachment-set", "co-1", "user-1", "key-1"),
            "attachment-set-6034d3978342b9bfa1e6e5e1b0f2f3c0"
        );
        assert_eq!(
            stable_id("attachment-upload", "co-1", "user-1", "key-1").len(),
            "attachment-upload-".len() + 32
        );
    }

    #[test]
    fn component_ref_trim_and_length_use_js_semantics() {
        assert_eq!(
            normalized_component_ref(Some("  ctx\t")),
            Some("ctx".into())
        );
        assert_eq!(normalized_component_ref(Some("   ")), None);
        assert_eq!(normalized_component_ref(None), None);
        assert_eq!(js_length("\u{1F600}"), 1);
    }

    #[test]
    fn recorded_match_requires_every_field_and_the_compat_flag() {
        let row = AttachmentSetRow {
            id: "set-1".into(),
            company_id: "co-1".into(),
            target_type: "product".into(),
            target_id: "prod-1".into(),
            component_kind: "record".into(),
            component_ref: Some("ctx".into()),
            purpose_key: "product_image".into(),
            expected_target_version: 3,
            policy_version: 1,
            classification: "internal".into(),
            required_count: 0,
            max_files: 50,
            state: "draft".into(),
            created_at: 1,
            updated_at: 1,
        };
        let input = input();
        assert!(matches_recorded(&row, &input, Some("ctx"), false, false));
        assert!(!matches_recorded(&row, &input, Some("ctx"), true, false));
        assert!(!matches_recorded(&row, &input, None, false, false));
        let mut changed = input.clone();
        changed.expected_target_version = 4;
        assert!(!matches_recorded(&row, &changed, Some("ctx"), false, false));
    }

    #[test]
    fn persisted_json_escapes_less_than_like_safe_json() {
        let mut input = input();
        input.target_id = "a<b".into();
        assert_eq!(
            set_created_details(&input, true),
            "{\"targetType\":\"product\",\"targetId\":\"a\\u003cb\",\"purposeKey\":\"product_image\",\"expectedTargetVersion\":3,\"compatibilityAdapter\":true}"
        );
        assert_eq!(
            audience_json("internal", 1),
            "{\"classification\":\"internal\",\"policyVersion\":1}"
        );
    }
}

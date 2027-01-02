//! Pure contract for the legacy bare uploads routes:
//! `POST /api/v1/holdings/{holdingSlug}/uploads` and
//! `PUT /api/v1/holdings/{holdingSlug}/uploads/{id}/content`.
//!
//! Byte-parity port of the retained TS handlers
//! (`platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/uploads/route.ts`
//! and `.../uploads/[id]/content/route.ts`): the POST zod schema (13 owner
//! types, 7 media types, string bounds in JS length units, bytes
//! 1..=10 MiB, positive optional expected version), the bare-route error
//! vocabulary, the PUT content-type normalization and compatibility-context
//! recheck, and the read-only intake refusal. Execution stays in
//! `adapters::native_r3_uploads` behind the retained application plans and
//! use cases; this module mints no session, actor, scope or storage
//! authority.

use crate::domain::attachment_create_set::js_length;
use crate::domain::attachment_legacy_policy::{legacy_attachment_policy, legacy_context_matches};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

pub const CREATE_PATH: &str = "/api/v1/holdings/{holding_slug}/uploads";
pub const CONTENT_PATH: &str = "/api/v1/holdings/{holding_slug}/uploads/{upload_id}/content";

/// Retained POST schema `ownerType` enum (13 owners). The adapters test
/// pins this list equal to `application::attachment_bare_upload`.
pub const OWNER_TYPES: [&str; 13] = [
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

/// Retained POST schema `mediaType` allowlist (7 types).
pub const MEDIA_TYPES: [&str; 7] = [
    "image/jpeg",
    "image/png",
    "image/webp",
    "image/heic",
    "image/heif",
    "application/pdf",
    "text/csv",
];

pub const MAX_BARE_BYTES: i64 = 10 * 1024 * 1024;
/// JS safe-integer ceiling the retained Rust transport applies to
/// `expectedVersion` (`attachment_http::validate_bare_upload`).
pub const MAX_EXPECTED_VERSION: i64 = 9_007_199_254_740_991;

/// One validated bare-upload create (`POST /uploads` body). Unknown JSON
/// fields are ignored, exactly as the retained zod object strips them.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BareUploadInput {
    pub owner_type: String,
    pub expected_version: Option<i64>,
    pub owner_id: String,
    pub purpose: String,
    pub filename: String,
    pub media_type: String,
    pub bytes: i64,
}

fn validation_failed() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Invalid upload.")
}

fn field<'a>(body: &'a serde_json::Value, name: &str) -> Result<&'a str, BusinessError> {
    body.get(name)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(validation_failed)
}

/// Parse and validate one POST body against the retained zod schema.
/// Every failure is the retained 422 `VALIDATION_FAILED` carrying the
/// route fallback message `Invalid upload.` (the retained Rust transport
/// already collapsed the zod first-issue message to this fallback).
pub fn parse_bare_upload(body: &serde_json::Value) -> Result<BareUploadInput, BusinessError> {
    let owner_type = field(body, "ownerType")?.to_owned();
    let owner_id = field(body, "ownerId")?.to_owned();
    let purpose = field(body, "purpose")?.to_owned();
    let filename = field(body, "filename")?.to_owned();
    let media_type = field(body, "mediaType")?.to_owned();
    let bytes = body
        .get("bytes")
        .and_then(serde_json::Value::as_i64)
        .ok_or_else(validation_failed)?;
    let expected_version = match body.get("expectedVersion") {
        None | Some(serde_json::Value::Null) => None,
        Some(value) => Some(value.as_i64().ok_or_else(validation_failed)?),
    };
    let valid = OWNER_TYPES.contains(&owner_type.as_str())
        && expected_version.is_none_or(|value| (1..=MAX_EXPECTED_VERSION).contains(&value))
        && (1..=128).contains(&js_length(&owner_id))
        && (1..=64).contains(&js_length(&purpose))
        && (1..=255).contains(&js_length(&filename))
        && MEDIA_TYPES.contains(&media_type.as_str())
        && (1..=MAX_BARE_BYTES).contains(&bytes);
    if !valid {
        return Err(validation_failed());
    }
    Ok(BareUploadInput {
        owner_type,
        expected_version,
        owner_id,
        purpose,
        filename,
        media_type,
        bytes,
    })
}

/// Retained route key gate: `Idempotency-Key` must match
/// `^[a-zA-Z0-9:_.-]{8,180}$` (the shared attachment command-key rule).
pub fn valid_command_key(key: &str) -> bool {
    crate::domain::attachment_command::valid_command_key(key)
}

pub fn command_key_required() -> BusinessError {
    BusinessError::invalid(
        "COMMAND_KEY_REQUIRED",
        "A valid Idempotency-Key is required.",
    )
}

pub fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

/// Retained rollback refusal, byte-identical on both routes.
pub fn attachments_read_only() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ATTACHMENTS_READ_ONLY",
        "Attachment intake is disabled during rollback. Existing clean bound evidence remains readable.",
    )
}

/// The retained read-only branch runs before the command-key and policy
/// checks on POST, and before the owner peel-off on PUT.
pub fn require_intake_open(read_only: bool) -> Result<(), BusinessError> {
    if read_only {
        Err(attachments_read_only())
    } else {
        Ok(())
    }
}

/// Unmapped legacy owner/purpose (the POST route's 422, identical to the
/// application plan's refusal).
pub fn purpose_unsupported() -> BusinessError {
    BusinessError::invalid(
        "ATTACHMENT_PURPOSE_UNSUPPORTED",
        "This legacy file purpose is not registered. Use an explicit attachment set and purpose.",
    )
}

pub fn upload_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "UPLOAD_NOT_FOUND",
        "Upload intent was not migrated to an authorized attachment set.",
    )
}

pub fn upload_type() -> BusinessError {
    BusinessError::invalid(
        "UPLOAD_TYPE",
        "Content-Type must match the reserved file type.",
    )
}

pub fn compatibility_context_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "ATTACHMENT_COMPATIBILITY_CONTEXT_CHANGED",
        "This legacy upload no longer matches an approved domain binding context.",
    )
}

/// PUT content-type normalization: first `;` segment, trimmed, lowercased
/// (retained route lines 53-57). A missing header normalizes to `None`.
pub fn normalize_header_media(content_type: Option<&str>) -> Option<String> {
    content_type.map(|value| {
        value
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_lowercase()
    })
}

/// PUT media gate: the normalized header must equal the reserved media
/// type exactly, else 422 `UPLOAD_TYPE`.
pub fn require_media_match(
    reserved_media_type: &str,
    content_type: Option<&str>,
) -> Result<(), BusinessError> {
    if normalize_header_media(content_type).as_deref() == Some(reserved_media_type) {
        Ok(())
    } else {
        Err(upload_type())
    }
}

/// PUT compatibility-context recheck (retained route lines 69-87): the
/// legacy mapping for the reservation's owner/purpose must exist and match
/// its purpose key, component kind and ref (with the `staff_task`
/// `task:`-prefix special case). Drift is 409
/// `ATTACHMENT_COMPATIBILITY_CONTEXT_CHANGED`.
#[allow(clippy::too_many_arguments)]
pub fn compat_context_ok(
    owner_type: &str,
    purpose: &str,
    purpose_key: &str,
    component_kind: &str,
    component_ref: Option<&str>,
) -> bool {
    legacy_attachment_policy(owner_type, purpose).is_some_and(|mapped| {
        legacy_context_matches(
            &mapped,
            owner_type,
            purpose_key,
            component_kind,
            component_ref,
        )
    })
}

pub fn require_compat_context_ok(
    owner_type: &str,
    purpose: &str,
    purpose_key: &str,
    component_kind: &str,
    component_ref: Option<&str>,
) -> Result<(), BusinessError> {
    if compat_context_ok(
        owner_type,
        purpose,
        purpose_key,
        component_kind,
        component_ref,
    ) {
        Ok(())
    } else {
        Err(compatibility_context_changed())
    }
}

/// Holding slug grammar shared with the retained attachment transports.
pub fn valid_slug(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 128
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

/// Upload id grammar: the retained Rust transport's link-id bound. The TS
/// route has no id gate of its own (the reservation load 404s), so this is
/// only a transport bound, never an authority decision.
pub fn valid_upload_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && !value
            .bytes()
            .any(|byte| byte.is_ascii_control() || matches!(byte, b'/' | b'\\' | b'?' | b'#'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body() -> serde_json::Value {
        serde_json::json!({
            "ownerType": "expense_claim",
            "ownerId": "expense-1",
            "purpose": "receipt",
            "filename": "receipt.pdf",
            "mediaType": "application/pdf",
            "bytes": 42,
        })
    }

    #[test]
    fn parse_accepts_retained_schema_and_strips_unknown_fields() {
        let mut value = body();
        value["unexpected"] = serde_json::json!(true);
        let parsed = parse_bare_upload(&value).expect("valid");
        assert_eq!(parsed.owner_type, "expense_claim");
        assert_eq!(parsed.expected_version, None);
        assert_eq!(parsed.bytes, 42);
        let mut with_version = body();
        with_version["expectedVersion"] = serde_json::json!(3);
        assert_eq!(
            parse_bare_upload(&with_version).unwrap().expected_version,
            Some(3)
        );
    }

    #[test]
    fn parse_refuses_schema_drifts_with_validation_failed() {
        let mut cases = Vec::new();
        let mut bad_owner = body();
        bad_owner["ownerType"] = serde_json::json!("project");
        cases.push(bad_owner);
        let mut bad_media = body();
        bad_media["mediaType"] = serde_json::json!("image/gif");
        cases.push(bad_media);
        let mut zero_bytes = body();
        zero_bytes["bytes"] = serde_json::json!(0);
        cases.push(zero_bytes);
        let mut huge_bytes = body();
        huge_bytes["bytes"] = serde_json::json!(10 * 1024 * 1024 + 1);
        cases.push(huge_bytes);
        let mut float_bytes = body();
        float_bytes["bytes"] = serde_json::json!(1.5);
        cases.push(float_bytes);
        let mut zero_version = body();
        zero_version["expectedVersion"] = serde_json::json!(0);
        cases.push(zero_version);
        let mut long_owner = body();
        long_owner["ownerId"] = serde_json::json!("x".repeat(129));
        cases.push(long_owner);
        let mut empty_purpose = body();
        empty_purpose["purpose"] = serde_json::json!("");
        cases.push(empty_purpose);
        let mut long_filename = body();
        long_filename["filename"] = serde_json::json!("f".repeat(256));
        cases.push(long_filename);
        let mut missing = body();
        missing.as_object_mut().unwrap().remove("filename");
        cases.push(missing);
        for case in cases {
            let error = parse_bare_upload(&case).unwrap_err();
            assert_eq!(error.code, "VALIDATION_FAILED", "{case}");
            assert_eq!(error.message, "Invalid upload.");
        }
        // Boundary values pass: 10 MiB exactly, JS-length measured bounds.
        let mut edge = body();
        edge["bytes"] = serde_json::json!(10 * 1024 * 1024);
        edge["ownerId"] = serde_json::json!("x".repeat(128));
        assert!(parse_bare_upload(&edge).is_ok());
    }

    #[test]
    fn command_key_matches_retained_regex() {
        assert!(!valid_command_key("1234567"));
        assert!(valid_command_key("12345678"));
        assert!(valid_command_key(&"k".repeat(180)));
        assert!(!valid_command_key(&"k".repeat(181)));
        assert!(!valid_command_key("has space ok"));
        assert!(valid_command_key("legacy-upload-bind-1_2.3:4"));
    }

    #[test]
    fn header_media_normalizes_like_the_retained_route() {
        assert_eq!(
            normalize_header_media(Some("Application/PDF; charset=binary")),
            Some("application/pdf".to_owned())
        );
        assert_eq!(
            normalize_header_media(Some(" text/csv ")),
            Some("text/csv".to_owned())
        );
        assert_eq!(normalize_header_media(None), None);
        assert!(require_media_match("application/pdf", Some("application/pdf")).is_ok());
        let error = require_media_match("application/pdf", Some("text/csv")).unwrap_err();
        assert_eq!(error.code, "UPLOAD_TYPE");
        assert!(require_media_match("application/pdf", None).is_err());
    }

    #[test]
    fn compat_context_requires_exact_legacy_match() {
        assert!(compat_context_ok(
            "expense_claim",
            "receipt",
            "receipt",
            "record",
            Some("legacy-upload-adapter"),
        ));
        assert!(!compat_context_ok(
            "expense_claim",
            "receipt",
            "receipt",
            "record",
            Some("other"),
        ));
        assert!(!compat_context_ok(
            "expense_claim",
            "payment_slip",
            "payment_slip",
            "action",
            None,
        ));
        // staff_task dynamic ref accepts any task:-prefixed ref only.
        assert!(compat_context_ok(
            "staff_task",
            "evidence",
            "task_evidence",
            "action",
            Some("task:open"),
        ));
        assert!(!compat_context_ok(
            "staff_task",
            "evidence",
            "task_evidence",
            "action",
            Some("other:open"),
        ));
        let error = require_compat_context_ok(
            "expense_claim",
            "receipt",
            "merchant_receipt",
            "record",
            Some("legacy-upload-adapter"),
        )
        .unwrap_err();
        assert_eq!(error.code, "ATTACHMENT_COMPATIBILITY_CONTEXT_CHANGED");
    }

    #[test]
    fn read_only_refusal_precedes_other_gates() {
        assert!(require_intake_open(false).is_ok());
        let error = require_intake_open(true).unwrap_err();
        assert_eq!(error.code, "ATTACHMENTS_READ_ONLY");
        assert_eq!(
            error.message,
            "Attachment intake is disabled during rollback. Existing clean bound evidence remains readable."
        );
    }

    #[test]
    fn enums_match_retained_schema_counts() {
        assert_eq!(OWNER_TYPES.len(), 13);
        assert_eq!(MEDIA_TYPES.len(), 7);
        assert!(OWNER_TYPES.contains(&"staff_task"));
        assert!(OWNER_TYPES.contains(&"commerce_order_delivery"));
        assert!(!MEDIA_TYPES.contains(&"image/gif"));
    }
}

//! Pure types and bounds for the native customer-portal attachments slice.
//!
//! The retired portal route (`attachments/[[...path]]/route.ts`) accepted:
//! one strict create-set body, one strict reserve-file body and one strict
//! withdraw body (all behind a 32 KiB JSON bound and an idempotency key),
//! the fixed customer-support-evidence purpose literals on the sets read,
//! a preview-only content variant, and one bounded raw upload (10 MiB,
//! exactly the reserved size). The verified session, the Holding binding
//! scope and every files-owned read/write stay composition facts behind
//! the application port; no SQL and no I/O belong in this file.
use crate::domain::portal::js_trim;
use serde::Deserialize;

pub const JSON_BODY_LIMIT: usize = 32 * 1024;
pub const UPLOAD_MAX_BYTES: usize = 10 * 1024 * 1024;
pub const MAX_ID_UNITS: usize = 180;
pub const MAX_COMPONENT_REF_UNITS: usize = 180;
pub const MAX_FILENAME_UNITS: usize = 255;
pub const MAX_MEDIA_TYPE_UNITS: usize = 100;
pub const MAX_CAPTION_UNITS: usize = 1000;
pub const MIN_REASON_UNITS: usize = 3;
pub const MAX_REASON_UNITS: usize = 1000;
pub const TARGET_TYPE: &str = "customer_access_binding";
pub const PURPOSE_KEY: &str = "customer_support_evidence";
pub const COMPONENT_KIND: &str = "action";
pub const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

fn units(value: &str) -> usize {
    value.chars().count()
}

/// Strict retired create-set body. Unknown fields are rejected by serde
/// before this validation runs.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PortalCreateSetBody {
    pub target_type: String,
    pub target_id: String,
    pub component_kind: String,
    pub component_ref: Option<String>,
    pub purpose_key: String,
    pub expected_target_version: i64,
}

pub fn valid_create_set(body: &PortalCreateSetBody) -> bool {
    body.target_type == TARGET_TYPE
        && body.purpose_key == PURPOSE_KEY
        && body.component_kind == COMPONENT_KIND
        && (1..=MAX_ID_UNITS).contains(&units(&body.target_id))
        && body
            .component_ref
            .as_ref()
            .is_none_or(|value| units(value) <= MAX_COMPONENT_REF_UNITS)
        && (1..=MAX_SAFE_INTEGER).contains(&body.expected_target_version)
}

/// Strict retired reserve-file body.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PortalReserveFileBody {
    pub filename: String,
    pub media_type: String,
    pub bytes: i64,
    pub caption: Option<String>,
}

pub fn valid_reserve_file(body: &PortalReserveFileBody) -> bool {
    (1..=MAX_FILENAME_UNITS).contains(&units(&body.filename))
        && (1..=MAX_MEDIA_TYPE_UNITS).contains(&units(&body.media_type))
        && (1..=UPLOAD_MAX_BYTES as i64).contains(&body.bytes)
        && body
            .caption
            .as_ref()
            .is_none_or(|value| units(value) <= MAX_CAPTION_UNITS)
}

/// Strict retired withdraw body. The reason is trimmed first, exactly like
/// the route's `z.string().trim().min(3).max(1000)`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PortalWithdrawBody {
    pub reason: String,
}

pub fn valid_withdraw_reason(reason: &str) -> Option<String> {
    let trimmed = js_trim(reason);
    (MIN_REASON_UNITS..=MAX_REASON_UNITS)
        .contains(&units(trimmed))
        .then(|| trimmed.to_owned())
}

/// The route's command-key pattern: `^[a-zA-Z0-9:_.-]{8,180}$`.
pub fn valid_command_key(value: &str) -> bool {
    (8..=180).contains(&value.chars().count())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'.' | b'-'))
}

/// One path identifier (link, set or upload id): non-empty, bounded, and
/// free of controls. Overlong ids are simply not this owner's routes.
pub fn valid_portal_attachment_id(value: &str) -> bool {
    (1..=MAX_ID_UNITS).contains(&units(value)) && !value.chars().any(char::is_control)
}

/// JS `encodeURIComponent`, as used by the route to build the upload URL.
pub fn encode_uri_component(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => encoded.push(byte as char),
            _ => {
                encoded.push('%');
                encoded.push_str(&format!("{byte:02X}"));
            }
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_set_accepts_the_retired_literals_and_bounds() {
        let body: PortalCreateSetBody = serde_json::from_str(
            r#"{"targetType":"customer_access_binding","targetId":"b-1","componentKind":"action","purposeKey":"customer_support_evidence","expectedTargetVersion":2}"#,
        )
        .unwrap();
        assert!(valid_create_set(&body));
    }

    #[test]
    fn create_set_rejects_wrong_literals_empty_target_and_bad_version() {
        for json in [
            r#"{"targetType":"other","targetId":"b-1","componentKind":"action","purposeKey":"customer_support_evidence","expectedTargetVersion":2}"#,
            r#"{"targetType":"customer_access_binding","targetId":"","componentKind":"action","purposeKey":"customer_support_evidence","expectedTargetVersion":2}"#,
            r#"{"targetType":"customer_access_binding","targetId":"b-1","componentKind":"note","purposeKey":"customer_support_evidence","expectedTargetVersion":2}"#,
            r#"{"targetType":"customer_access_binding","targetId":"b-1","componentKind":"action","purposeKey":"other","expectedTargetVersion":2}"#,
            r#"{"targetType":"customer_access_binding","targetId":"b-1","componentKind":"action","purposeKey":"customer_support_evidence","expectedTargetVersion":0}"#,
        ] {
            let body: PortalCreateSetBody = serde_json::from_str(json).unwrap();
            assert!(!valid_create_set(&body), "{json}");
        }
    }

    #[test]
    fn bodies_reject_unknown_fields() {
        assert!(
            serde_json::from_str::<PortalReserveFileBody>(
                r#"{"filename":"a.txt","mediaType":"text/plain","bytes":4,"extra":1}"#
            )
            .is_err()
        );
    }

    #[test]
    fn reserve_file_enforces_filename_media_bytes_and_caption_bounds() {
        let ok: PortalReserveFileBody =
            serde_json::from_str(r#"{"filename":"a.txt","mediaType":"text/plain","bytes":4}"#)
                .unwrap();
        assert!(valid_reserve_file(&ok));
        for json in [
            r#"{"filename":"","mediaType":"text/plain","bytes":4}"#,
            r#"{"filename":"a.txt","mediaType":"","bytes":4}"#,
            r#"{"filename":"a.txt","mediaType":"text/plain","bytes":0}"#,
            r#"{"filename":"a.txt","mediaType":"text/plain","bytes":10485761}"#,
        ] {
            let body: PortalReserveFileBody = serde_json::from_str(json).unwrap();
            assert!(!valid_reserve_file(&body), "{json}");
        }
    }

    #[test]
    fn withdraw_reason_is_trimmed_then_bounded() {
        assert_eq!(
            valid_withdraw_reason("  duplicate upload  "),
            Some("duplicate upload".into())
        );
        assert_eq!(valid_withdraw_reason("  ab "), None);
        assert_eq!(valid_withdraw_reason("   "), None);
    }

    #[test]
    fn withdraw_reason_bounds_count_unicode_scalars() {
        assert!(valid_withdraw_reason(&"é".repeat(1000)).is_some());
        assert_eq!(valid_withdraw_reason(&"é".repeat(1001)), None);
        assert!(valid_withdraw_reason(&"😀".repeat(1000)).is_some());
        assert_eq!(valid_withdraw_reason(&"😀".repeat(1001)), None);
    }

    #[test]
    fn command_key_matches_the_retired_pattern() {
        assert!(valid_command_key("cmd-0001"));
        assert!(!valid_command_key("short"));
        assert!(!valid_command_key("has space in key"));
        assert!(!valid_command_key(&"x".repeat(181)));
    }

    #[test]
    fn encode_uri_component_matches_js() {
        assert_eq!(encode_uri_component("up/1 x"), "up%2F1%20x");
        assert_eq!(encode_uri_component("Az09-_.!~*'()"), "Az09-_.!~*'()");
    }
}

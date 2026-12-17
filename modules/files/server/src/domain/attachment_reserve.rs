//! Pure domain facts for the generic native attachment file reservation.
//!
//! Mirrors retained TS `reserveAttachmentFile`
//! (`application/attachments/service.ts`): the `attachment-upload` stable
//! token (`stable_id` in `attachment_create_set`), the derived draft link
//! id, the recorded-reservation replay comparison, the metadata bounds and
//! the persisted `file.reserved` audit payload, with no database or HTTP
//! access.
use crate::domain::attachment_create_set::js_length;
use erpx_platform_shared_server::public::BusinessError;

/// One exact reserve request after transport validation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReserveFileInput {
    pub filename: String,
    pub media_type: String,
    pub bytes: i64,
    pub caption: Option<String>,
    pub supersedes_link_id: Option<String>,
}

/// The `attachment_sets` row columns the reserve flow reads.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReserveTargetSetRow {
    pub id: String,
    pub company_id: String,
    pub target_type: String,
    pub target_id: String,
    pub component_kind: String,
    pub purpose_key: String,
    pub expected_target_version: i64,
    pub max_files: i64,
    pub state: String,
}

/// The `RD_FILES_UPLOAD_INTENT_LINK` row: the recorded upload intent joined
/// with its draft link, used by both replay branches.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecordedReservationRow {
    pub attachment_set_id: String,
    pub attachment_link_id: String,
    pub original_name: String,
    pub media_type: String,
    pub declared_bytes: i64,
    pub expires_at: i64,
    pub caption: Option<String>,
    pub supersedes_link_id: Option<String>,
}

/// The result of one successful reservation, mirroring the TS return shape.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReserveFileResult {
    pub upload_intent_id: String,
    pub attachment_link_id: String,
    pub upload_url: String,
    pub expires_at: i64,
}

/// TS `attachment-link-${token.slice(token.lastIndexOf("-") + 1)}`: the
/// draft link id derives from the upload token's stable hash suffix.
pub fn reserve_link_id(token: &str) -> String {
    let suffix = token.rsplit('-').next().unwrap_or(token);
    format!("attachment-link-{suffix}")
}

/// The retained replay comparison shared by the outer recorded branch and
/// the locked recheck: set, trimmed filename, media type, declared bytes,
/// trimmed-or-null caption and supersedes link must all match exactly.
/// `filename`/`caption` are the already-trimmed request values.
#[allow(clippy::too_many_arguments)]
pub fn matches_recorded(
    recorded: &RecordedReservationRow,
    set_id: &str,
    filename: &str,
    media_type: &str,
    bytes: i64,
    caption: Option<&str>,
    supersedes_link_id: Option<&str>,
) -> bool {
    recorded.attachment_set_id == set_id
        && recorded.original_name == filename
        && recorded.media_type == media_type
        && recorded.declared_bytes == bytes
        && recorded.caption.as_deref() == caption
        && recorded.supersedes_link_id.as_deref() == supersedes_link_id
}

/// TS metadata bounds on the trimmed filename/caption: non-empty filename
/// of at most 255 Unicode scalars, caption of at most 1000.
pub fn assert_reserve_metadata(filename: &str, caption: Option<&str>) -> Result<(), BusinessError> {
    if filename.is_empty()
        || js_length(filename) > 255
        || caption.is_some_and(|value| js_length(value) > 1000)
    {
        return Err(BusinessError::invalid(
            "ATTACHMENT_METADATA",
            "Check the filename and caption.",
        ));
    }
    Ok(())
}

fn safe_json_string(value: &str) -> String {
    serde_json::to_string(value)
        .expect("a string always serializes")
        .replace('<', "\\u003c")
}

/// TS `safeJson({filename, mediaType, bytes})` persisted on the
/// `file.reserved` event, in the same insertion order `JSON.stringify`
/// produced.
pub fn reserved_event_json(filename: &str, media_type: &str, bytes: i64) -> String {
    format!(
        "{{\"filename\":{},\"mediaType\":{},\"bytes\":{}}}",
        safe_json_string(filename),
        safe_json_string(media_type),
        bytes,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recorded() -> RecordedReservationRow {
        RecordedReservationRow {
            attachment_set_id: "set-1".into(),
            attachment_link_id: "attachment-link-abc123".into(),
            original_name: "photo.jpg".into(),
            media_type: "image/jpeg".into(),
            declared_bytes: 100,
            expires_at: 999,
            caption: Some("front".into()),
            supersedes_link_id: Some("link-old".into()),
        }
    }

    #[test]
    fn link_id_derives_from_token_suffix() {
        assert_eq!(
            reserve_link_id("attachment-upload-b02e3fa3033decff6800bfbd95e3c78c"),
            "attachment-link-b02e3fa3033decff6800bfbd95e3c78c"
        );
        assert_eq!(reserve_link_id("token"), "attachment-link-token");
    }

    #[test]
    fn recorded_match_requires_every_field() {
        let row = recorded();
        assert!(matches_recorded(
            &row,
            "set-1",
            "photo.jpg",
            "image/jpeg",
            100,
            Some("front"),
            Some("link-old")
        ));
        assert!(!matches_recorded(
            &row,
            "set-2",
            "photo.jpg",
            "image/jpeg",
            100,
            Some("front"),
            Some("link-old")
        ));
        assert!(!matches_recorded(
            &row,
            "set-1",
            "photo.jpg",
            "image/jpeg",
            100,
            None,
            Some("link-old")
        ));
        assert!(!matches_recorded(
            &row,
            "set-1",
            "photo.jpg",
            "image/jpeg",
            101,
            Some("front"),
            Some("link-old")
        ));
        assert!(!matches_recorded(
            &row,
            "set-1",
            "photo.jpg",
            "image/jpeg",
            100,
            Some("front"),
            None
        ));
    }

    #[test]
    fn metadata_bounds_use_unicode_scalars() {
        assert!(assert_reserve_metadata("a.txt", None).is_ok());
        assert_eq!(
            assert_reserve_metadata("", None).unwrap_err().code,
            "ATTACHMENT_METADATA"
        );
        assert_eq!(
            assert_reserve_metadata(&"x".repeat(256), None)
                .unwrap_err()
                .code,
            "ATTACHMENT_METADATA"
        );
        assert_eq!(
            assert_reserve_metadata(&"\u{1F600}".repeat(256), None)
                .unwrap_err()
                .code,
            "ATTACHMENT_METADATA"
        );
        assert!(assert_reserve_metadata(&"\u{1F600}".repeat(255), None).is_ok());
        assert!(assert_reserve_metadata(&"ก".repeat(255), None).is_ok());
        assert!(assert_reserve_metadata(&"ก".repeat(256), None).is_err());
        assert_eq!(
            assert_reserve_metadata("a.txt", Some(&"y".repeat(1001)))
                .unwrap_err()
                .code,
            "ATTACHMENT_METADATA"
        );
    }

    #[test]
    fn reserved_event_payload_keeps_retained_key_order_and_escapes() {
        assert_eq!(
            reserved_event_json("a<b.jpg", "image/jpeg", 42),
            "{\"filename\":\"a\\u003cb.jpg\",\"mediaType\":\"image/jpeg\",\"bytes\":42}"
        );
    }
}

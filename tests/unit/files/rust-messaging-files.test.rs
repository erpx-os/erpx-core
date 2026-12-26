//! Files-side Messaging quarantine, scan and variant policy. No database.
use erpx_files_server::public::messaging_files::{
    MessagingSource, messaging_storage_quota_exceeded, messaging_upload_ids,
    valid_messaging_attachment_source, validate_messaging_upload, MessagingFileVariant,
    MAX_MESSAGING_FILE_BYTES,
};

fn checksum() -> String {
    "a".repeat(64)
}

#[test]
fn only_original_and_preview_variants_are_accepted() {
    assert_eq!(
        MessagingFileVariant::parse("original").unwrap(),
        MessagingFileVariant::Original
    );
    assert_eq!(
        MessagingFileVariant::parse("preview").unwrap(),
        MessagingFileVariant::Preview
    );
    let error = MessagingFileVariant::parse("thumbnail").unwrap_err();
    assert_eq!(error.code, "MESSAGING_INPUT_INVALID");
    assert_eq!(MAX_MESSAGING_FILE_BYTES, 10 * 1024 * 1024);
}

#[test]
fn only_clean_available_sources_are_readable() {
    let checksum = checksum();
    assert!(valid_messaging_attachment_source(
        MessagingSource {
            source_state: Some("available"),
            scanned_at: Some(1),
            scanner_definition_at: Some(1),
            revoked_at: None,
            destroyed_at: None,
            bytes: Some(512),
            checksum_sha256: Some(&checksum),
            media_type: Some("application/pdf"),
        },
    ));
    // Quarantined, unscanned, malware-rejected and destroyed sources all fail.
    for state in [
        "quarantined",
        "scanning",
        "scan_error",
        "malware_rejected",
        "destroyed",
    ] {
        assert!(!valid_messaging_attachment_source(
            MessagingSource {
                source_state: Some(state),
                scanned_at: Some(1),
                scanner_definition_at: Some(1),
                revoked_at: None,
                destroyed_at: None,
                bytes: Some(512),
                checksum_sha256: Some(&checksum),
                media_type: Some("application/pdf"),
            },
        ));
    }
    assert!(!valid_messaging_attachment_source(
        MessagingSource {
            source_state: Some("available"),
            scanned_at: None,
            scanner_definition_at: Some(1),
            revoked_at: None,
            destroyed_at: None,
            bytes: Some(512),
            checksum_sha256: Some(&checksum),
            media_type: Some("application/pdf"),
        },
    ));
    assert!(!valid_messaging_attachment_source(
        MessagingSource {
            source_state: Some("available"),
            scanned_at: Some(1),
            scanner_definition_at: None,
            revoked_at: None,
            destroyed_at: None,
            bytes: Some(512),
            checksum_sha256: Some(&checksum),
            media_type: Some("application/pdf"),
        },
    ));
    assert!(!valid_messaging_attachment_source(
        MessagingSource {
            source_state: Some("available"),
            scanned_at: Some(1),
            scanner_definition_at: Some(1),
            revoked_at: Some(1),
            destroyed_at: None,
            bytes: Some(512),
            checksum_sha256: Some(&checksum),
            media_type: Some("application/pdf"),
        },
    ));
    assert!(!valid_messaging_attachment_source(
        MessagingSource {
            source_state: Some("available"),
            scanned_at: Some(1),
            scanner_definition_at: Some(1),
            revoked_at: None,
            destroyed_at: Some(1),
            bytes: Some(512),
            checksum_sha256: Some(&checksum),
            media_type: Some("application/pdf"),
        },
    ));
}

#[test]
fn source_metadata_is_bounded_and_typed() {
    let checksum = checksum();
    assert!(!valid_messaging_attachment_source(
        MessagingSource {
            source_state: Some("available"),
            scanned_at: Some(1),
            scanner_definition_at: Some(1),
            revoked_at: None,
            destroyed_at: None,
            bytes: Some(0),
            checksum_sha256: Some(&checksum),
            media_type: Some("application/pdf"),
        },
    ));
    assert!(!valid_messaging_attachment_source(
        MessagingSource {
            source_state: Some("available"),
            scanned_at: Some(1),
            scanner_definition_at: Some(1),
            revoked_at: None,
            destroyed_at: None,
            bytes: Some(MAX_MESSAGING_FILE_BYTES as i64 + 1),
            checksum_sha256: Some(&checksum),
            media_type: Some("application/pdf"),
        },
    ));
    assert!(!valid_messaging_attachment_source(
        MessagingSource {
            source_state: Some("available"),
            scanned_at: Some(1),
            scanner_definition_at: Some(1),
            revoked_at: None,
            destroyed_at: None,
            bytes: Some(512),
            checksum_sha256: Some("not-a-checksum"),
            media_type: Some("application/pdf"),
        },
    ));
    assert!(!valid_messaging_attachment_source(
        MessagingSource {
            source_state: Some("available"),
            scanned_at: Some(1),
            scanner_definition_at: Some(1),
            revoked_at: None,
            destroyed_at: None,
            bytes: Some(512),
            checksum_sha256: Some(&checksum),
            media_type: Some(""),
        },
    ));
}

#[test]
fn upload_validation_matches_the_retained_ts_intake() {
    let file_id = "10000000-0000-4000-8000-000000000001";
    let validated =
        validate_messaging_upload(file_id, " notes.csv ", "text/csv", b"a,b\n1,2").unwrap();
    assert_eq!(validated.name, "notes.csv");
    assert_eq!(validated.checksum_sha256.len(), 64);
    for (id, name, media, body, code) in [
        (
            "file-1",
            "notes.csv",
            "text/csv",
            &b"a,b"[..],
            "MESSAGING_INPUT_INVALID",
        ),
        (
            file_id,
            " ",
            "text/csv",
            &b"a,b"[..],
            "MESSAGING_INPUT_INVALID",
        ),
        (
            file_id,
            "notes.csv",
            "application/json",
            &b"a,b"[..],
            "MESSAGING_INPUT_INVALID",
        ),
        (file_id, "notes.csv", "text/csv", &b""[..], "FILE_TYPE"),
        (
            file_id,
            "notes.pdf",
            "application/pdf",
            &b"a,b"[..],
            "FILE_TYPE",
        ),
    ] {
        assert_eq!(
            validate_messaging_upload(id, name, media, body)
                .unwrap_err()
                .code,
            code
        );
    }
}

#[test]
fn upload_ids_and_quota_are_deterministic() {
    let file_id = "10000000-0000-4000-8000-000000000001";
    let ids = messaging_upload_ids("company", "owner", file_id);
    assert_eq!(ids.command_key, format!("chat-upload-{file_id}"));
    assert_eq!(
        ids.source_id,
        format!("attachment-{}", ids.upload_intent_id)
    );
    assert_eq!(
        ids.object_key,
        format!("quarantine/{}/original", ids.upload_intent_id)
    );
    assert_eq!(ids, messaging_upload_ids("company", "owner", file_id));
    assert!(!messaging_storage_quota_exceeded(1, 2, 3, 6));
    assert!(messaging_storage_quota_exceeded(1, 2, 4, 6));
}

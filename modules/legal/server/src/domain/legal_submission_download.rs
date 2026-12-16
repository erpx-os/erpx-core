//! Pure facts and refusals for the Legal external-submission download.
//!
//! One `legal_external_uploads` row (joined to its share's item) plus its
//! canonical-original bytes. Mirrors the retained TypeScript
//! `externalSubmission` family (`application/documents.ts`); the Files
//! owner supplies original bytes through a composition port, never through
//! a bare object key here. There is no format selection, no stored-text
//! body and no disposed/frozen refusal for submissions.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// One external upload with its share's item, as the retained
/// `legal_rd_document_submission` row (`SELECT u.*,s.item_id ...`) reads it.
/// `object_key` is deliberately absent: a missing attachment link is a
/// refusal, so bytes are only ever read through the canonical link.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalSubmissionDownloadSource {
    pub id: String,
    pub item_id: String,
    pub name: String,
    pub media_type: String,
    pub checksum: String,
    pub bytes: i64,
    pub attachment_link_id: Option<String>,
    pub attachment_source_id: Option<String>,
}

/// Verified bytes with the exact download name and media type. The HTTP
/// adapter only renders headers and the body from this value.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalSubmissionDownload {
    pub bytes: Vec<u8>,
    pub media_type: String,
    pub name: String,
}

/// Retained submission-row miss. The TS access() miss for an out-of-scope
/// item is also 404 LEGAL_NOT_FOUND, with a different message; the drafted
/// single visible-source query reports both as this miss (see REPORT D2).
pub fn submission_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "LEGAL_NOT_FOUND",
        "Submission unavailable.",
    )
}

/// Retained disabled-Company refusal from `access(item, "legal.export")`
/// (`application/access.ts`: permission other than `legal.read` requires
/// `legal_rd_settings_enabled`).
pub fn submission_disabled() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "LEGAL_DISABLED",
        "Legal is read-only until enabled for this Company.",
    )
}

/// Retained refusal for an upload with no canonical attachment link.
pub fn submission_attachment_link_required() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "LEGAL_ATTACHMENT_LINK_REQUIRED",
        "This submission has not been migrated to the current attachment lifecycle.",
    )
}

/// Retained byte-integrity refusal: the TS `fail()` default is
/// 422 LEGAL_INVALID (unlike the document family's 409 LEGAL_INTEGRITY).
/// In practice the canonical reader re-verifies the checksum first and
/// surfaces FILE_ORIGINAL_CHANGED; this check is the belt-and-braces
/// re-verification the document download also performs.
pub fn submission_integrity() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "LEGAL_INVALID",
        "File integrity check failed.",
    )
}

/// The retained attachment disposition: literal `submission` ASCII fallback
/// plus the RFC 5987 UTF-8 name. Percent-encoding matches the JavaScript
/// `encodeURIComponent` the retained handler used.
pub fn submission_content_disposition(name: &str) -> String {
    let mut encoded = String::with_capacity(name.len());
    for byte in name.bytes() {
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
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    format!("attachment; filename=\"submission\"; filename*=UTF-8''{encoded}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disposition_encoding_matches_encode_uri_component() {
        assert_eq!(
            submission_content_disposition("รายงาน final.pdf"),
            "attachment; filename=\"submission\"; filename*=UTF-8''%E0%B8%A3%E0%B8%B2%E0%B8%A2%E0%B8%87%E0%B8%B2%E0%B8%99%20final.pdf"
        );
        assert_eq!(submission_not_found().code, "LEGAL_NOT_FOUND");
        assert_eq!(submission_disabled().code, "LEGAL_DISABLED");
        assert_eq!(
            submission_attachment_link_required().code,
            "LEGAL_ATTACHMENT_LINK_REQUIRED"
        );
        assert_eq!(submission_integrity().code, "LEGAL_INVALID");
    }
}

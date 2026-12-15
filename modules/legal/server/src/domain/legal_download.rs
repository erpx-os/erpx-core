//! Pure facts and refusals for the Legal document download.
//!
//! One document row plus its bytes. Authorization (`legal.read` +
//! `legal.export`), visibility, the destroyed/retention refusals and the
//! format rules mirror the retained TypeScript `documentExport` family
//! (`application/documents.ts`); the Files owner supplies original bytes
//! through a composition port, never through a bare object key here.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// DOCX media type for the generated `?format=docx` download.
pub const DOCX_MEDIA_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
/// PDF media type for the generated `?format=pdf` download.
pub const PDF_MEDIA_TYPE: &str = "application/pdf";

/// The selected document version with its retention flags, as the retained
/// `legal_rd_document` row plus links read it. `body` is the stored text;
/// linked originals never depend on it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalDownloadSource {
    pub id: String,
    pub item_id: String,
    pub name: String,
    pub media_type: String,
    pub checksum: String,
    pub bytes: i64,
    pub body: String,
    pub object_key: Option<String>,
    pub attachment_link_id: Option<String>,
    pub attachment_source_id: Option<String>,
    pub disposed: bool,
    pub destroying: bool,
}

/// Verified bytes with the exact download name and media type. The HTTP
/// adapter only renders headers and the body from this value.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalDownload {
    pub bytes: Vec<u8>,
    pub media_type: String,
    pub name: String,
}

/// The retained export-format gate of the native records export
/// (`LEGAL_EXPORT_FORMAT`); `None` selects the original.
pub fn parse_download_format(format: Option<&str>) -> Result<Option<&'static str>, BusinessError> {
    match format {
        None => Ok(None),
        Some("txt") => Ok(Some("txt")),
        Some("pdf") => Ok(Some("pdf")),
        Some("docx") => Ok(Some("docx")),
        Some(_) => Err(BusinessError::new(
            FailureKind::InvalidInput,
            "LEGAL_EXPORT_FORMAT",
            "Choose the original, text, PDF or DOCX export.",
        )),
    }
}

/// Retained `documentAccess` miss for one document id.
pub fn download_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "LEGAL_NOT_FOUND",
        "Document unavailable.",
    )
}

/// Retained destroyed-content refusal. The HTTP adapter maps this code to
/// `410 Gone`, as the auxiliary adapter already does.
pub fn document_disposed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "LEGAL_DOCUMENT_DISPOSED",
        "Document content was destroyed under an approved retention policy. \
         Metadata and destruction evidence remain.",
    )
}

/// Retained in-progress retention refusal (`state='executing'` only).
pub fn document_frozen() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "LEGAL_RETENTION_FROZEN",
        "Document retention is in progress. Review or resume the preserved \
         manifest before reading content.",
    )
}

/// Retained refusal for a stored object with no canonical attachment link.
pub fn attachment_link_required() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "LEGAL_ATTACHMENT_LINK_REQUIRED",
        "This document has not been migrated to the current attachment lifecycle.",
    )
}

/// Retained byte-integrity refusal for the stored body and the canonical
/// original alike.
pub fn document_integrity() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "LEGAL_INTEGRITY",
        "Document integrity check failed.",
    )
}

/// The retained attachment disposition: literal `document` ASCII fallback
/// plus the RFC 5987 UTF-8 name. Percent-encoding matches the JavaScript
/// `encodeURIComponent` the retained handler used.
pub fn content_disposition(name: &str) -> String {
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
    format!("attachment; filename=\"document\"; filename*=UTF-8''{encoded}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disposition_encoding_matches_encode_uri_component() {
        assert_eq!(
            content_disposition("รายงาน final.pdf"),
            "attachment; filename=\"document\"; filename*=UTF-8''%E0%B8%A3%E0%B8%B2%E0%B8%A2%E0%B8%87%E0%B8%B2%E0%B8%99%20final.pdf"
        );
        assert_eq!(parse_download_format(Some("docx")).unwrap(), Some("docx"));
        assert_eq!(
            parse_download_format(Some("html")).unwrap_err().code,
            "LEGAL_EXPORT_FORMAT"
        );
        assert_eq!(document_disposed().code, "LEGAL_DOCUMENT_DISPOSED");
    }
}

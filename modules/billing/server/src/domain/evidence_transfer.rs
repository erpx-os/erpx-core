//! Native Billing evidence upload/download facts.
//!
//! Mirrors the retained TypeScript `evidence` actions in
//! `application/api.ts`: Platform-private intake of one PDF/PNG/JPEG up to
//! 10 MiB into quarantine, and Platform download of one `available` evidence
//! row with an access audit decision. Byte storage, content detection and
//! scanner readiness stay behind application ports; composition binds them.
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};

pub const MAX_EVIDENCE_BYTES: usize = 10 * 1024 * 1024;
pub const ALLOWED_MIMES: [&str; 3] = ["application/pdf", "image/png", "image/jpeg"];
const PENDING_STATES: [&str; 4] = ["legacy_unscanned", "quarantined", "scanning", "scan_error"];

pub fn evidence_not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Evidence not found.")
}

pub fn evidence_not_available() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "EVIDENCE_NOT_AVAILABLE",
        "Evidence is quarantined, rejected, or awaiting a clean scan.",
    )
}

pub fn evidence_file_unavailable() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Evidence file missing.")
}

pub fn invalid_file(message: &'static str) -> BusinessError {
    BusinessError::invalid("INVALID_FILE", message)
}

pub fn file_too_large() -> BusinessError {
    BusinessError::new(FailureKind::Conflict, "FILE_TOO_LARGE", "Maximum 10 MiB.")
}

pub fn attachments_read_only() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ATTACHMENTS_READ_ONLY",
        "Billing evidence intake is disabled during attachment rollback. Existing clean evidence remains readable.",
    )
}

pub fn attachment_upload_freeze() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ATTACHMENT_UPLOAD_FREEZE",
        "Billing evidence intake is briefly paused for final storage reconciliation.",
    )
}

pub fn scanner_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ATTACHMENT_SCANNER_UNAVAILABLE",
        "Billing evidence intake requires a healthy malware scanner and current signatures.",
    )
}

/// Retained TS upload conflict (`409 KEY_CONFLICT`, evidence-specific text).
pub fn evidence_key_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "KEY_CONFLICT",
        "Upload key already used.",
    )
}

/// Retained TS upload account gate (`409 ACCOUNT_REQUIRED`).
pub fn evidence_account_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "ACCOUNT_REQUIRED",
        "Enroll this Holding before adding evidence.",
    )
}

pub fn evidence_store_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "BILLING_EVIDENCE_STORE_UNAVAILABLE",
        "The native Billing evidence store is unavailable.",
    )
}

#[derive(Clone, Debug)]
pub struct EvidenceSource {
    pub id: String,
    pub holding_id: String,
    pub object_key: Option<String>,
    pub size: i64,
    pub sha256: String,
    pub source_state: String,
    pub mime: String,
    pub filename: String,
}

impl EvidenceSource {
    /// Stored object key, falling back to the retained `{holding}/{id}` key.
    pub fn stored_key(&self) -> String {
        self.object_key
            .clone()
            .unwrap_or_else(|| format!("{}/{}", self.holding_id, self.id))
    }

    pub fn is_pending(&self) -> bool {
        PENDING_STATES.contains(&self.source_state.as_str())
    }
}

#[derive(Clone, Debug)]
pub struct UploadEvidence {
    pub key: CommandKey,
    pub mime: String,
    pub filename: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ValidatedUpload {
    pub key: String,
    pub mime: String,
    pub filename: String,
}

impl UploadEvidence {
    pub fn validate(&self) -> Result<ValidatedUpload, BusinessError> {
        // Retained TS bounds `filename.length`, i.e. UTF-16 code units.
        let filename_units: usize = self.filename.chars().map(|c| c.len_utf16()).sum();
        if !ALLOWED_MIMES.contains(&self.mime.as_str()) || filename_units > 200 {
            return Err(invalid_file("Use a PDF, PNG or JPEG up to 10 MiB."));
        }
        if self.bytes.len() > MAX_EVIDENCE_BYTES {
            return Err(file_too_large());
        }
        Ok(ValidatedUpload {
            key: self.key.as_str().to_owned(),
            mime: self.mime.clone(),
            filename: self.filename.clone(),
        })
    }
}

#[derive(Clone, Debug)]
pub struct DownloadEvidence {
    pub evidence_id: String,
}

impl DownloadEvidence {
    pub fn validate(&self) -> Result<String, BusinessError> {
        if self.evidence_id.is_empty() || self.evidence_id.chars().count() > 200 {
            return Err(evidence_not_found());
        }
        Ok(self.evidence_id.clone())
    }
}

/// Retained quarantine object key for one upload id.
pub fn quarantine_object_key(holding_id: &str, evidence_id: &str) -> String {
    format!("{holding_id}/quarantine/{evidence_id}/original")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn upload(mime: &str, filename: &str, size: usize) -> UploadEvidence {
        UploadEvidence {
            key: CommandKey::new("billing:evidence:1").unwrap(),
            mime: mime.into(),
            filename: filename.into(),
            bytes: vec![7u8; size],
        }
    }

    #[test]
    fn validates_allowed_uploads_and_rejects_others() {
        assert!(upload("application/pdf", "invoice.pdf", 3).validate().is_ok());
        assert!(upload("image/png", "scan.png", 0).validate().is_ok());
        let gif = upload("image/gif", "a.gif", 3).validate().unwrap_err();
        assert_eq!(gif.code, "INVALID_FILE");
        let long = upload("application/pdf", &"x".repeat(201), 3)
            .validate()
            .unwrap_err();
        assert_eq!(long.code, "INVALID_FILE");
        // TS `length` counts UTF-16 units: 101 astral chars = 202 units.
        let astral = upload("application/pdf", &"😀".repeat(101), 3)
            .validate()
            .unwrap_err();
        assert_eq!(astral.code, "INVALID_FILE");
        assert!(upload("application/pdf", &"😀".repeat(100), 3)
            .validate()
            .is_ok());
    }

    #[test]
    fn rejects_body_over_ten_mebibytes() {
        let err = upload("application/pdf", "a.pdf", MAX_EVIDENCE_BYTES + 1)
            .validate()
            .unwrap_err();
        assert_eq!(err.code, "FILE_TOO_LARGE");
    }

    #[test]
    fn download_id_bounds_and_pending_states() {
        assert!(DownloadEvidence { evidence_id: "ev-1".into() }.validate().is_ok());
        assert!(DownloadEvidence { evidence_id: String::new() }.validate().is_err());
        let mut source = EvidenceSource {
            id: "ev-1".into(),
            holding_id: "h001".into(),
            object_key: None,
            size: 3,
            sha256: "abc".into(),
            source_state: "quarantined".into(),
            mime: "application/pdf".into(),
            filename: "a.pdf".into(),
        };
        assert!(source.is_pending());
        assert_eq!(source.stored_key(), "h001/ev-1");
        source.source_state = "available".into();
        assert!(!source.is_pending());
        source.object_key = Some("h001/quarantine/ev-1/original".into());
        assert_eq!(source.stored_key(), "h001/quarantine/ev-1/original");
        assert_eq!(
            quarantine_object_key("h001", "ev-1"),
            "h001/quarantine/ev-1/original"
        );
    }
}

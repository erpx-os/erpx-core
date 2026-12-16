//! Native hospitality tax-document domain: exact port of the TS
//! `domain/hospitality-tax-documents.ts` zod schema and row/result shapes.
//! Validation mirrors the schema: uuid ids, trimmed bounded strings, ISO
//! date, nonnegative integer minor amounts with tax not exceeding total.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "camelCase")]
pub enum TaxDocumentCommand {
    #[serde(rename_all = "camelCase")]
    Record {
        #[serde(rename = "invoiceId")]
        invoice_id: String,
        issuer: String,
        #[serde(rename = "externalReference")]
        external_reference: String,
        #[serde(rename = "issuedOn")]
        issued_on: String,
        #[serde(rename = "documentTotalMinor")]
        document_total_minor: i64,
        #[serde(rename = "documentTaxMinor")]
        document_tax_minor: i64,
        reason: String,
    },
    #[serde(rename_all = "camelCase")]
    Verify {
        #[serde(rename = "invoiceId")]
        invoice_id: String,
        #[serde(rename = "documentId")]
        document_id: String,
        #[serde(rename = "expectedVersion")]
        expected_version: i64,
    },
    #[serde(rename_all = "camelCase")]
    Void {
        #[serde(rename = "invoiceId")]
        invoice_id: String,
        #[serde(rename = "documentId")]
        document_id: String,
        #[serde(rename = "expectedVersion")]
        expected_version: i64,
        reason: String,
    },
}

impl TaxDocumentCommand {
    pub fn action(&self) -> &'static str {
        match self {
            Self::Record { .. } => "record",
            Self::Verify { .. } => "verify",
            Self::Void { .. } => "void",
        }
    }

    pub fn invoice_id(&self) -> &str {
        match self {
            Self::Record { invoice_id, .. } => invoice_id,
            Self::Verify { invoice_id, .. } => invoice_id,
            Self::Void { invoice_id, .. } => invoice_id,
        }
    }

    pub fn document_id(&self) -> Option<&str> {
        match self {
            Self::Record { .. } => None,
            Self::Verify { document_id, .. } => Some(document_id),
            Self::Void { document_id, .. } => Some(document_id),
        }
    }

    /// Record id the workflow receipt binds (TS: record -> invoiceId,
    /// verify/void -> documentId).
    pub fn record_id(&self) -> &str {
        self.document_id().unwrap_or_else(|| self.invoice_id())
    }

    pub fn operation(&self) -> String {
        format!("hospitality.tax_document.{}", self.action())
    }

    /// Zod-equivalent validation (after serde shape admission). Trims the
    /// bounded strings in place, exactly as the TS `.trim()` steps do.
    pub fn validate(&mut self) -> Result<(), BusinessError> {
        if !valid_uuid(self.invoice_id()) {
            return Err(invalid_id());
        }
        match self {
            Self::Record {
                issuer,
                external_reference,
                issued_on,
                document_total_minor,
                document_tax_minor,
                reason,
                ..
            } => {
                *issuer = issuer.trim().to_owned();
                *external_reference = external_reference.trim().to_owned();
                *reason = reason.trim().to_owned();
                if !bounded(issuer, 2, 160)
                    || !bounded(external_reference, 2, 100)
                    || !bounded(reason, 3, 500)
                    || !valid_iso_date(issued_on)
                    || *document_total_minor < 0
                    || *document_tax_minor < 0
                    || *document_tax_minor > *document_total_minor
                {
                    return Err(invalid_command());
                }
            }
            Self::Verify {
                document_id,
                expected_version,
                ..
            } => {
                if !valid_uuid(document_id) || *expected_version < 1 {
                    return Err(invalid_command());
                }
            }
            Self::Void {
                document_id,
                expected_version,
                reason,
                ..
            } => {
                *reason = reason.trim().to_owned();
                if !valid_uuid(document_id) || *expected_version < 1 || !bounded(reason, 3, 500) {
                    return Err(invalid_command());
                }
            }
        }
        Ok(())
    }
}

fn bounded(value: &str, min: usize, max: usize) -> bool {
    // JS string length counts UTF-16 units; count units to match zod bounds.
    let units = value.encode_utf16().count();
    (min..=max).contains(&units)
}

/// UUID shape (8-4-4-4-12 hex), mirroring `z.string().uuid()`.
pub fn valid_uuid(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 36
        && bytes.iter().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                *byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        })
}

/// Strict `YYYY-MM-DD` calendar date, mirroring `z.iso.date()`.
pub fn valid_iso_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !bytes
        .iter()
        .enumerate()
        .all(|(index, byte)| matches!(index, 4 | 7) || byte.is_ascii_digit())
    {
        return false;
    }
    let year: i64 = value[0..4].parse().unwrap_or(-1);
    let month: u32 = value[5..7].parse().unwrap_or(0);
    let day: u32 = value[8..10].parse().unwrap_or(0);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        _ => 0,
    };
    (1..=12).contains(&month) && day >= 1 && day <= days
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invoice {
    pub id: String,
    pub company_id: String,
    pub source_type: String,
    pub source_id: String,
    pub currency: String,
    pub total_minor: i64,
    pub tax_minor: i64,
    pub status: String,
    pub branch_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Document {
    pub id: String,
    pub company_id: String,
    pub invoice_id: String,
    pub source_type: String,
    pub issuer: String,
    pub external_reference: String,
    pub issued_on: String,
    pub currency: String,
    pub total_minor: i64,
    pub tax_minor: i64,
    pub document_total_minor: Option<i64>,
    pub document_tax_minor: Option<i64>,
    pub state: String,
    pub version: i64,
    pub recorded_by: String,
    pub verified_by: Option<String>,
    pub voided_by: Option<String>,
    pub reason: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaxDocumentResult {
    pub id: String,
    pub state: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InvoiceSummary {
    pub id: String,
    pub source_type: String,
    pub currency: String,
    pub total_minor: i64,
    pub tax_minor: i64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaxDocumentView {
    pub invoice: InvoiceSummary,
    pub documents: Vec<Document>,
    pub can_record: bool,
    pub can_review: bool,
    pub user_id: String,
}

pub fn invalid_id() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Use a valid document identifier.")
}

pub fn invalid_command() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Document tax cannot exceed its total.",
    )
}

pub fn invoice_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "TAX_DOCUMENT_INVOICE_NOT_FOUND",
        "Hotel or restaurant invoice not found in this workspace.",
    )
}

pub fn document_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "TAX_DOCUMENT_NOT_FOUND",
        "Document reference not found.",
    )
}

pub fn permission_view() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role cannot view this document reference.",
    )
}

pub fn permission_record() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role cannot record this document reference.",
    )
}

pub fn permission_review() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "A Finance approver must review this reference.",
    )
}

pub fn front_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FRONT_COMMAND_FORBIDDEN",
        "Independent document review belongs in Finance.",
    )
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

pub fn invoice_not_posted() -> BusinessError {
    conflict(
        "INVOICE_NOT_POSTED",
        "Issue the operational invoice before recording an external tax document.",
    )
}

pub fn stale_document() -> BusinessError {
    conflict(
        "STALE_DOCUMENT",
        "Document reference changed. Reload and review again.",
    )
}

pub fn independent_review_required() -> BusinessError {
    conflict(
        "INDEPENDENT_REVIEW_REQUIRED",
        "A different Finance approver must verify a recorded reference.",
    )
}

pub fn invoice_changed() -> BusinessError {
    conflict(
        "INVOICE_CHANGED",
        "Invoice amount, tax, currency, or status changed. Review the source before verifying.",
    )
}

pub fn already_voided() -> BusinessError {
    conflict(
        "ALREADY_VOIDED",
        "This reference was already voided.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record_json() -> serde_json::Value {
        serde_json::json!({
            "action":"record",
            "invoiceId":"00000000-0000-4000-8000-000000000001",
            "issuer":"  Issuer  ",
            "externalReference":"TAX-1",
            "issuedOn":"2026-09-01",
            "documentTotalMinor":10700,
            "documentTaxMinor":700,
            "reason":"Reviewed original paper"
        })
    }

    #[test]
    fn record_command_trims_and_validates_bounds() {
        let mut command: TaxDocumentCommand =
            serde_json::from_value(record_json()).unwrap();
        command.validate().unwrap();
        match &command {
            TaxDocumentCommand::Record { issuer, .. } => assert_eq!(issuer, "Issuer"),
            _ => panic!("expected record"),
        }
        assert_eq!(command.operation(), "hospitality.tax_document.record");
        assert_eq!(
            command.record_id(),
            "00000000-0000-4000-8000-000000000001"
        );
    }

    #[test]
    fn rejects_bad_uuid_date_amounts_and_lengths() {
        let mut bad = record_json();
        bad["invoiceId"] = serde_json::json!("not-a-uuid");
        let mut command: TaxDocumentCommand = serde_json::from_value(bad).unwrap();
        assert_eq!(command.validate().unwrap_err().code, "VALIDATION_FAILED");

        let mut tax_over = record_json();
        tax_over["documentTaxMinor"] = serde_json::json!(10701);
        let mut command: TaxDocumentCommand = serde_json::from_value(tax_over).unwrap();
        assert_eq!(command.validate().unwrap_err().code, "VALIDATION_FAILED");

        let mut bad_date = record_json();
        bad_date["issuedOn"] = serde_json::json!("2026-02-29");
        let mut command: TaxDocumentCommand = serde_json::from_value(bad_date).unwrap();
        assert!(command.validate().is_err());

        let mut short_reason = record_json();
        short_reason["reason"] = serde_json::json!("no");
        let mut command: TaxDocumentCommand = serde_json::from_value(short_reason).unwrap();
        assert!(command.validate().is_err());
    }

    #[test]
    fn unknown_fields_are_stripped_like_zod_and_bad_versions_rejected() {
        // zod objects strip unknown keys rather than rejecting them.
        let mut extra = record_json();
        extra["bogus"] = serde_json::json!(true);
        let mut command: TaxDocumentCommand =
            serde_json::from_value(extra).expect("unknown keys are stripped");
        assert!(command.validate().is_ok());

        let verify = serde_json::json!({
            "action":"verify",
            "invoiceId":"00000000-0000-4000-8000-000000000001",
            "documentId":"00000000-0000-4000-8000-000000000002",
            "expectedVersion":0
        });
        let mut command: TaxDocumentCommand = serde_json::from_value(verify).unwrap();
        assert!(command.validate().is_err());
        assert_eq!(command.document_id(), Some("00000000-0000-4000-8000-000000000002"));
    }

    #[test]
    fn iso_date_leap_year_rules() {
        assert!(valid_iso_date("2024-02-29"));
        assert!(!valid_iso_date("2026-02-29"));
        assert!(!valid_iso_date("2026-13-01"));
        assert!(!valid_iso_date("2026-9-01"));
        assert!(valid_uuid("00000000-0000-4000-8000-000000000001"));
        assert!(!valid_uuid("00000000-0000-4000-8000-00000000001"));
    }
}

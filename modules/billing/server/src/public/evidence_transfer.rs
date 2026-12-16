//! Native Billing evidence upload/download.
pub use crate::adapters::evidence_transfer_postgres::PgBillingEvidenceTransfer;
pub use crate::application::evidence_transfer::{
    BillingEvidenceTransferRepository, DownloadedEvidence, EvidenceByteStore, EvidenceIntakePorts,
    FailClosedEvidenceIntake, RetainQuarantine, UnavailableEvidenceByteStore, UploadOutcome,
    download_evidence, upload_evidence,
};
pub use crate::domain::evidence_transfer::{
    DownloadEvidence, EvidenceSource, UploadEvidence, ValidatedUpload,
};

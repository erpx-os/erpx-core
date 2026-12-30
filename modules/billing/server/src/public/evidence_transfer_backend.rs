//! Owner-local backend for the native Billing evidence-transfer router.
//!
//! Composition binds the real session, scanner, byte-store and intake
//! adapters per registered Holding target in one line (see the adapters
//! module doc); `fail_closed` remains the unbound 503 placeholder.
pub use crate::adapters::evidence_transfer_backend::{
    BillingEvidenceIntake, BillingEvidenceScannerPort, BillingEvidenceSessionPort,
    BillingEvidenceTransferBackend, ClamScanBillingEvidenceScanner,
    ClamdBillingEvidenceConfig, ClamdBillingEvidenceScanner,
    EvidenceDetect, FailClosedBillingEvidenceScannerPort, FailClosedBillingEvidenceSessionPort,
    FilesystemEvidenceByteStore, HeaderBillingEvidenceSessionPort, InMemoryEvidenceByteStore,
    detect_evidence_media_type,
};

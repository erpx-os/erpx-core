//! Owner-local backend for the native Billing evidence scan-drain router.
//!
//! Composition binds the real session, scanner execution, byte-store and
//! intake adapters per registered Holding target in one line (see the
//! adapters module doc); `fail_closed` remains the unbound 503 placeholder.
pub use crate::adapters::evidence_scan_backend::{
    BillingEvidenceScanBackend, BoundEvidenceDrainPorts, ClamScanBillingEvidenceScanPort,
    ClamdBillingEvidenceScanPort,
};

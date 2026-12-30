//! Bind note for `finance_payment_export_http`
//! (`POST .../finance/payments/export`).
//!
//! The retained 503 stub router
//! (`finance_payment_export_stub_http`) is superseded by the
//! owner-local real router in `finance_payment_export_http`
//! and is no longer mounted. Composition supplies one
//! target per registered Holding (`host`, `holding_slug`,
//! exact `origin`) plus the authenticated backend
//! (`crate::finance_payment_export::FinancePaymentExportBackend`):
//! registered Host/Holding target (404 `NOT_FOUND`), exact
//! origin (403 `ORIGIN_FORBIDDEN`), bounded 64 KiB JSON body
//! (413 `BODY_TOO_LARGE` / 422 `INVALID_JSON`), selection
//! validation (422 `VALIDATION_FAILED` "Select released
//! payments." when `paymentIds` is missing/empty/non-string),
//! the `Idempotency-Key` gate, then the owner command
//! (authorized session, Company scope, purchase witness,
//! released-payment read, retained CSV/digest receipt). Do
//! not re-pin the stub router on this route.

/// Retained TS selection error, mirrored for PDA wiring tests.
/// The router itself remains authoritative for this response.
pub const PAYMENT_EXPORT_SELECTION_CODE: &str = "VALIDATION_FAILED";
pub const PAYMENT_EXPORT_SELECTION_MESSAGE: &str = "Select released payments.";

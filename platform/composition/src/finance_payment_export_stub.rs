//! DRAFT r19 (not merged): PDA bind note for
//! `finance_payment_export_stub_http` — there is intentionally
//! NO backend struct and NO backend trait for this router.
//!
//! The owner-local stub router already reproduces the retained
//! TS catch-all arm (`POST finance/payments/export`) fail-closed,
//! in this exact order: registered Host/Holding target (404
//! `NOT_FOUND`), exact origin (403 `ORIGIN_FORBIDDEN`), bounded
//! 64 KiB JSON body (413 `BODY_TOO_LARGE` / 422 `INVALID_JSON`),
//! selection validation (422 `VALIDATION_FAILED` "Select released
//! payments." when `paymentIds` is missing/empty/non-string),
//! then always 503 `NATIVE_SERVICE_PAYMENT_ACTION_UNAVAILABLE`
//! "This payment action is currently unavailable. Your draft is
//! retained." There is no Idempotency-Key gate and no session or
//! purchase decision in the stub: the standalone Payments
//! workspace owns the real action, and the TS arm never reached
//! its service either. Composition therefore supplies only
//! targets `{host, holding_slug, origin}` plus the origin policy;
//! see `PDA_SNIPPETS.md`. Do not invent a backend trait for this
//! router, and do not pin `payments/export` without this bind
//! (prep REPORT §5/§9).

/// Retained TS stub error codes, mirrored for PDA wiring tests.
/// The router itself remains authoritative for both responses.
pub const PAYMENT_EXPORT_SELECTION_CODE: &str = "VALIDATION_FAILED";
pub const PAYMENT_EXPORT_SELECTION_MESSAGE: &str = "Select released payments.";
pub const PAYMENT_EXPORT_UNAVAILABLE_CODE: &str = "NATIVE_SERVICE_PAYMENT_ACTION_UNAVAILABLE";
pub const PAYMENT_EXPORT_UNAVAILABLE_MESSAGE: &str =
    "This payment action is currently unavailable. Your draft is retained.";

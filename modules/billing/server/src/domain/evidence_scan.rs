//! Native Billing evidence scan-drain facts.
//!
//! Mirrors the retained TypeScript `drainBillingEvidenceScans` in
//! `application/evidence.ts`: claim due scan attempts under a 60s lease,
//! scan each quarantined original once, then either complete the lease
//! (clean/infected) or schedule a bounded retry (attempts 1..6 with
//! exponential backoff capped at 60s). Execution stays behind application
//! ports; composition binds the repository, byte store and scanner.
use super::command::request_invalid;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

pub const DEFAULT_DRAIN_LIMIT: u32 = 25;
pub const MAX_DRAIN_LIMIT: u32 = 100;
pub const SCAN_LEASE_MS: i64 = 60_000;
pub const SCAN_MAX_RETRY_ATTEMPT: i64 = 6;
pub const SCAN_BACKOFF_CAP_MS: i64 = 60_000;
pub const SCAN_RETRY_CODE_LIMIT: usize = 160;

pub fn offline_scan_requires_freeze() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "OFFLINE_BILLING_SCAN_REQUIRES_UPLOAD_FREEZE",
        "Offline Billing evidence scans require frozen uploads.",
    )
}

pub fn evidence_source_missing() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "BILLING_EVIDENCE_SOURCE_MISSING",
        "Billing evidence source is missing.",
    )
}

/// Drain command facts: `limit` bounds processed attempts per call
/// (retained TS default 25); `offline_migration` requires frozen uploads.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DrainEvidenceScans {
    pub limit: u32,
    pub offline_migration: bool,
}

impl Default for DrainEvidenceScans {
    fn default() -> Self {
        Self {
            limit: DEFAULT_DRAIN_LIMIT,
            offline_migration: false,
        }
    }
}

impl DrainEvidenceScans {
    pub fn validate(&self) -> Result<Self, BusinessError> {
        if self.limit < 1 || self.limit > MAX_DRAIN_LIMIT {
            return Err(request_invalid());
        }
        Ok(*self)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScanJob {
    pub id: String,
    pub evidence_id: String,
    pub attempt: i64,
}

/// Retained TS `BillingScanResult` from one scanner execution.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScanVerdict {
    pub clean: bool,
    pub engine: String,
    pub signature: Option<String>,
    pub definition_updated_at: i64,
}

pub fn lease_until(now: i64) -> i64 {
    now + SCAN_LEASE_MS
}

/// Retained backoff: `min(60_000, 1000 * 2**attempt)` for the failed attempt.
pub fn scan_backoff_ms(attempt: i64) -> i64 {
    if attempt <= 0 {
        return 1_000;
    }
    if attempt >= 6 {
        return SCAN_BACKOFF_CAP_MS;
    }
    (1_000i64 << attempt).min(SCAN_BACKOFF_CAP_MS)
}

/// Retained retry rule: schedule attempt+1 only while attempt < 6.
pub fn scan_retry_allowed(attempt: i64) -> bool {
    attempt < SCAN_MAX_RETRY_ATTEMPT
}

/// Retained retry code: the failing step's code, bounded to 160 chars.
pub fn scan_retry_code(code: &str) -> String {
    code.chars().take(SCAN_RETRY_CODE_LIMIT).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drain_defaults_and_bounds_match_retained_limit() {
        assert_eq!(DrainEvidenceScans::default().limit, 25);
        assert!(DrainEvidenceScans { limit: 1, offline_migration: false }.validate().is_ok());
        assert!(DrainEvidenceScans { limit: 100, offline_migration: true }.validate().is_ok());
        for limit in [0, 101, u32::MAX] {
            let err = DrainEvidenceScans { limit, offline_migration: false }.validate().unwrap_err();
            assert_eq!(err.code, "BILLING_REQUEST_INVALID");
        }
    }

    #[test]
    fn backoff_and_retry_ceiling_match_retained_ts() {
        assert_eq!(scan_backoff_ms(1), 2_000);
        assert_eq!(scan_backoff_ms(2), 4_000);
        assert_eq!(scan_backoff_ms(5), 32_000);
        assert_eq!(scan_backoff_ms(6), 60_000);
        assert_eq!(scan_backoff_ms(30), 60_000);
        assert!(scan_retry_allowed(5));
        assert!(!scan_retry_allowed(6));
        assert_eq!(lease_until(1_000), 61_000);
        assert_eq!(scan_retry_code(&"x".repeat(200)).chars().count(), 160);
    }
}

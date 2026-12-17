//! Public owner port for the Postgres Legal portal enrollment owners.
//!
//! Composition pins the wave-1 `enroll_router` port set from
//! `PgPortalEnrollAccess` (token verifier + Holding resolver ports) and
//! `PgPortalEnrollAttempt` over one shared `PortalEnrollPoolKeys`
//! registry, plus the identity-access account port and the manage-erpx
//! sensitive-email port. `PgPortalEnrollmentRecheck` backs the native
//! enrollment-continuation recheck read.

pub use crate::adapters::native_r3_legal_portal_enroll::{
    ENROLL_ATTEMPT_SQL, ENROLL_RECEIPT_INSERT_SQL, ENROLL_RECEIPT_READ_SQL, ENROLL_RECEIPT_RESULT,
    ENROLL_SHARE_RETAINED_SQL, ENROLL_SHARE_SQL, ENROLLMENT_CONTINUATION_SQL, PgPortalEnrollAccess,
    PgPortalEnrollAttempt, PgPortalEnrollReceipt, PgPortalEnrollmentRecheck, PortalEnrollClaims,
    PortalEnrollHoldingResolve, PortalEnrollPoolKeys, PortalEnrollTokenVerify,
    PortalEnrollmentRecheck, enroll_share_retained_sql, enroll_share_sql,
    enrollment_continuation_sql,
    enrollment_recheck_target, portal_enroll_ports, portal_enroll_ports_with_receipt,
    portal_enrollment_recheck,
};

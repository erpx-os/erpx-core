//! Public owner ports for staff upload staging and inline-document
//! backfill. Composition binds the per-Holding quarantine byte stores,
//! the scan attestation port, clock and identifier minting; both owners
//! fail closed (503 `LEGAL_SCAN_UNAVAILABLE`, malware 422
//! `LEGAL_UPLOAD_REJECTED`) until those bindings scan ready.
pub use crate::adapters::legal_inline_backfill::{
    INLINE_BOUND_LINK_SQL, INLINE_BOUND_SET_SQL, INLINE_DOCUMENT_SQL, INLINE_LINK_DOCUMENT_SQL,
    INLINE_UNLINK_DOCUMENT_SQL, InlineBackfillEligibility, InlineBackfillIds,
    InlineBackfillOutcome, PgInlineDocumentBackfill, inline_backfill_eligibility,
    inline_backfill_ids,
};
pub use crate::adapters::legal_upload_staging::{
    PgLegalUploadStagingPorts, STAFF_STAGED_SOURCE_SQL,
};

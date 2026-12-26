pub use crate::adapters::legal_inline_backfill::{
    INLINE_BOUND_LINK_SQL, INLINE_BOUND_SET_SQL, INLINE_DOCUMENT_SQL, INLINE_LINK_DOCUMENT_SQL,
    INLINE_UNLINK_DOCUMENT_SQL, InlineBackfillEligibility, InlineBackfillIds,
    InlineBackfillOutcome, PgInlineDocumentBackfill, inline_backfill_eligibility,
    inline_backfill_ids,
};
pub use crate::adapters::legal_upload_staging::{
    PgLegalUploadStagingPorts, STAFF_STAGED_SOURCE_SQL,
};

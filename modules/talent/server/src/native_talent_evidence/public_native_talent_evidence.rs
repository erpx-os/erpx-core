//! Stable owner surface for the native Talent executive-evidence read.
//!
//! Domain facts, the read-only query/handler port, the real sqlx reader and
//! the axum router constructor. Composition mounts the router with an owner
//! pool; nothing here prepares SQL in TypeScript or falls back to a TS reader.

pub use crate::native_talent_evidence::native_talent_evidence::{
    PgTalentEvidenceRead, TalentEvidenceTarget, router, router_for_holdings, router_with_reader,
};
pub use crate::native_talent_evidence::application_native_talent_evidence::{
    EvidenceFuture, EvidenceHandler, EvidenceQuery, EvidenceRange, TalentEvidenceRead,
};
pub use crate::native_talent_evidence::application_native_talent_exec::{
    EvidenceCursor, EvidenceSearchQuery, MetricRows, MetricRowsQuery, TalentExecFuture,
    TalentExecHandler, TalentExecRead,
};
pub use crate::native_talent_evidence::domain_native_talent_evidence::{
    EVIDENCE_APPLICATION_SQL, EVIDENCE_REQUISITION_SQL, EvidenceMetric, MAX_IDENTIFIER,
    METRIC_APPLICATION_STAGE_COUNTS, METRIC_OPEN_REQUISITIONS, TalentEvidence, invalid,
    range_required, unavailable, validate_id, validate_optional_scope,
};
pub use crate::native_talent_evidence::domain_native_talent_exec::MetricBreakdown;

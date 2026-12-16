//! Public surface for the native Executive evidence-access command stack
//! and the report-scoped evidence search/read HTTP ingress.
pub use crate::adapters::executive_evidence_http::{
    ExecutiveEvidenceHttpBackend, ExecutiveEvidenceHttpFuture, ExecutiveEvidenceHttpKind,
    ExecutiveEvidenceHttpRequest, ExecutiveEvidenceHttpTarget, executive_evidence_http_router,
};
pub use crate::adapters::executive_evidence_postgres::PgEvidenceAccessCommand;
pub use crate::adapters::executive_evidence_read_http::{
    EXECUTIVE_EVIDENCE_METRICS, EvidenceFilters, ExecutiveEvidenceReadBackend,
    ExecutiveEvidenceReadFuture, ExecutiveEvidenceReadHttpTarget, ExecutiveEvidenceReadRequest,
    ExecutiveEvidenceSearchRequest, executive_evidence_read_http_router,
};
pub use crate::adapters::executive_evidence_read_postgres::{
    DispatchRead, DispatchSearch, ExecutiveEvidenceActorResolver, ExecutiveEvidenceAuditWrite,
    ExecutiveEvidenceDispatch, ExecutiveEvidenceDispatchFuture, ExecutiveEvidenceReadActor,
    FailClosedEvidenceActorResolver, FailClosedEvidenceDispatch, PgExecutiveEvidenceReadBackend,
    REPORT_ACCESS_SQL, SHARE_ACCESS_SQL, SHARE_RECIPIENT_EFFECT_SQL,
};
pub use crate::application::executive_evidence::{
    EvidenceAccessRepository, EvidenceActor, EvidenceInsert, EvidenceLedgerEntry,
    StoredEvidenceReceipt, record_evidence_access,
};
pub use crate::application::executive_evidence_legal::{
    FailClosedLegalAudit, FailClosedLegalAuthority, FailClosedLegalCatalog, FailClosedLegalFacts,
    LegalAuditAction, LegalAuditRow, LegalCatalogItem, LegalEvidenceActor, LegalEvidenceAudit,
    LegalEvidenceAuthority, LegalEvidenceCatalog, LegalEvidenceFacts, LegalEvidenceFuture,
    LegalEvidenceItem, LegalEvidencePorts, LegalEvidenceRead, LegalEvidenceRecord,
    LegalEvidenceSearch, fail_closed_ports, read_legal_evidence, search_legal_evidence,
};
pub use crate::domain::executive_evidence_legal::{
    HOLD_FIELDS, HOLDS_METRIC, LEGAL_METRICS, LEGAL_PROVIDER_ID, LegalEvidenceCursor,
    LegalEvidenceFilters, LegalEvidenceRow, LegalEvidenceSearchInput, LegalHoldRow,
    LegalObligationRow, OBLIGATION_FIELDS, OBLIGATIONS_METRIC, decode_cursor, encode_cursor,
    is_legal_metric, legal_fields, legal_href, read_hash_input, search_hash_input,
};

//! The legal owner's supported Rust interface.
pub mod document_processing;
pub mod legal_wave3;
#[cfg(feature = "pdf-verifier")]
pub use crate::adapters::pdf_process::{BoundedPdfVerifier, PdfProcessLimits};
#[cfg(feature = "pdf-verifier")]
pub use crate::adapters::pdf_readiness::{PdfProviderProfile, PdfProviderReadiness};
#[cfg(feature = "pdf-verifier")]
pub use crate::adapters::pdf_resource_limits::{
    PDF_CHILD_DATA_LIMIT, enforce_pdf_child_resource_limits,
};
#[cfg(feature = "pdf-verifier")]
pub use crate::adapters::pdf_validation::{
    OperatorTrustStore, TrustMaterial, read_trust_directory, validate_signed_pdf,
};
#[cfg(feature = "pdf-verifier")]
pub use crate::adapters::postgres_pdf_verification::{
    PgLegalPdfVerificationBridge, PgPdfVerificationRepository,
};
pub use crate::adapters::postgres_processing::{
    PgLegalProcessingBridge, PgLegalProcessingRepository,
};
pub use crate::adapters::postgres_trust::{PgLegalTrustCommitAuthority, PgLegalTrustStore};
pub use crate::adapters::postgres_trust_commands::{
    PgLegalTrustWorkflow, execute_legal_trust_command,
};
#[cfg(feature = "trust-materials")]
pub use crate::adapters::trust_material_inspector::RustTrustMaterialInspector;
pub use crate::application::pdf_verification::{
    PdfVerificationRepository, PdfVerifierProcess, inspect_company_pdf_for_processing,
    verify_company_pdf,
};
pub use crate::application::trust_management::{
    LegalTrustChangePlan, LegalTrustCommandPorts, LegalTrustInspector, PreparedLegalTrustCommand,
    prepare_legal_trust_command,
};
pub use crate::domain::pdf_validation::{
    PdfValidationReport, SignatureValidation, ValidationState,
};
pub use crate::domain::pdf_verification::{
    ApprovedCompanyTrustMaterial, AuthorizedPdfSnapshot, LegalInspectionDocument,
    LegalOriginalRead, PDF_BUSINESS_LIMIT, PdfComputationReceipt, PdfComputeBudget,
    PdfVerificationEvidence, PdfVerificationFailure, PdfVerificationJob,
    PdfVerificationSnapshotStamp, TRUST_ITEM_BYTES_LIMIT, TRUST_ITEM_LIMIT, TrustMaterialKind,
    TrustMaterialReceipt, TrustMaterialState, VERIFICATION_ADMISSION_LIMIT,
    VERIFICATION_DEADLINE_SECONDS, VERIFICATION_OUTPUT_LIMIT,
};
pub use crate::domain::processing::{
    LegalProcessingActor, LegalProcessingCursor, LegalProcessingDocument, LegalProcessingJob,
    LegalProcessingKind, LegalProcessingLease, LegalProcessingReceipt, LegalProcessingScan,
    LegalProcessingStatus, PROCESSING_ATTEMPTS, PROCESSING_LEASE_MILLIS, PROCESSING_SCAN_LIMIT,
};
pub use crate::domain::trust_management::{
    InspectedTrustMaterial, LegalTrustActor, LegalTrustCommand, LegalTrustCommandRequest,
    LegalTrustReceipt, LegalTrustRecord,
};

#[cfg(feature = "document-provider")]
pub use crate::adapters::document_docx::extract_docx_text;
#[cfg(feature = "document-provider")]
pub use crate::adapters::document_engine::{
    DocumentChildRequest, DocumentChildResponse, DocumentToolConfiguration,
    enforce_document_child_resource_limits, extract_document_in_owned_child,
};
#[cfg(feature = "document-provider")]
pub use crate::adapters::document_process::{BoundedDocumentExtractor, DocumentProcessLimits};
#[cfg(feature = "document-provider")]
pub use crate::adapters::document_readiness::{
    DocumentProviderProfile, DocumentProviderReadiness, DocumentProviderResource,
};
#[cfg(feature = "pdf-verifier")]
pub use crate::adapters::postgres_pdf_processing::{
    LegalPdfProcessingRequest, inspect_claimed_legal_pdf, inspect_current_legal_pdf,
    prepare_current_legal_pdf, retain_current_legal_pdf,
};
pub use crate::adapters::postgres_processing_source::{
    CurrentLegalProcessingSource, LegalProcessingSourceRequest,
    load_current_legal_processing_source,
};
pub use crate::application::document_extraction::{
    DocumentExtractor, finish_document_extraction, unresolved_document_extraction,
};
pub use crate::application::processing::{LegalProcessingCommandPorts, queue_legal_processing};
pub use crate::domain::document_extraction::{
    DOCUMENT_INPUT_LIMIT, DocumentComputeBudget, DocumentExtractionFailure,
    DocumentExtractionInput, DocumentExtractionKind, DocumentExtractionReport,
    DocumentExtractionSource, EXTRACTION_DEADLINE_SECONDS, EXTRACTION_OUTPUT_LIMIT,
    EXTRACTION_PAGE_MAP_LIMIT, EXTRACTION_RETENTION_HEADROOM_MILLIS, EXTRACTION_TEXT_LIMIT,
    ExtractedDocument, ExtractedPage, ExtractionMethod, ExtractionStatus, LegalDocumentMediaType,
    SCANNED_PDF_PAGE_LIMIT,
};
pub use crate::domain::processing::{LegalProcessingQueueAuthority, PreparedLegalProcessingQueue};

#[cfg(feature = "pdf-verifier")]
pub use crate::application::pdf_verification::compute_prepared_legal_pdf;
#[cfg(feature = "pdf-verifier")]
pub use crate::domain::pdf_verification::{ComputedLegalPdf, PreparedLegalPdf};
pub mod processing_maintenance;
pub mod record_policy;

pub use crate::adapters::postgres_processing_queue::StagedLegalProcessingQueue;

pub mod processing_status;

pub mod attachment_migration_facts;
pub mod auxiliary;
pub mod executive_main_evidence_sources;
pub mod legal_access_sources;
pub mod legal_ai_http;
pub mod legal_approval_sources;
pub mod legal_attachment_facts_sources;
pub mod legal_canonical_attachment_sources;
pub mod legal_catchall_http;
pub mod legal_downloads;
pub mod legal_features_http;
pub mod legal_governance_http;
pub mod legal_integrations_sources;
pub mod legal_item_attachment_read;
pub mod legal_lawcorpus_http;
pub mod legal_lock_plan;
pub mod legal_operations_sources;
pub mod legal_plan_execute;
pub mod legal_portal_purchases_sources;
pub mod legal_purchases_sources;
pub mod legal_read_plan;
pub mod legal_read_tail_r16;
pub mod legal_read_tail_r25;
pub mod legal_read_tail_r29;
pub mod legal_read_tail_r38;
pub mod legal_read_tail_r39;
pub mod legal_read_tail_r42;
pub mod legal_read_tail_r44;
pub mod legal_read_tail_r48;
pub mod legal_record_sources;
pub mod legal_records;
pub mod legal_records_write_http;
pub mod legal_references_http;
pub mod legal_runtime_gate_sources;
pub mod legal_service_sources;
pub mod legal_signing_http;
pub mod legal_source_read_scope;
pub mod legal_sources_http;
pub mod legal_upload_staging;
pub mod legal_uploads_http;
pub mod legal_work;
pub mod native_command_http;
pub mod native_command_pg;
pub mod native_read_http;
pub mod operations;
pub mod package_obligation_read;
pub mod package_obligations;
pub mod queued_purchases;
pub mod trust_http;
pub mod work_purchases;

/// Source validation seam for the retained Legal destruction execution unit.
pub use crate::application::destruction_sources::{
    CurrentDestructionSource, DestructionCanonicalSource, DestructionDocument,
    DestructionLedgerEntry, DestructionUpload, LegalDestructionManifest,
    LegalDestructionManifestFacts, LegalDestructionSealFacts, LegalDestructionSourceFacts,
    LockedDestructionSource, legal_destruction_manifest, seal_legal_destruction_sources,
    validate_legal_destruction_sources,
};

pub use crate::adapters::runtime_mutation_authority::{
    LEGAL_RD_RUNTIME_MUTATION, PgRuntimeMutationAuthority, assert_runtime_mutation,
    dispatch_legal_runtime_mutation,
};

pub use crate::application::runtime_preservation_authority::{
    RuntimePreservationDestruction, RuntimePreservationMutationFacts,
    RuntimePreservationValidateFacts, assert_destruction, assert_mutation,
};

pub use crate::adapters::postgres_destruction::{
    LEGAL_RD_DESTRUCTION_MANIFEST, LegalDestructionJournal, PgLegalDestructionBridge,
    RetirementRecord,
    PgLegalDestructionManifestBridge, PgLegalDestructionValidate, PreparedLegalDestructionManifest,
    execute_legal_destruction, journal_legal_destruction, legal_destruction_candidate,
    legal_destruction_require_review, prepare_legal_destruction_manifest,
    read_legal_destruction_manifest, seal_legal_destruction_manifest,
    snapshot_legal_destruction_manifest, validate_legal_destruction_manifest,
};

/// Owner-local concrete destruction bridge and its fail-closed default. The
/// caller supplies the Files byte store and the external IAM/Commercial
/// fence; without them only the fail-closed bridge is available.
pub use crate::adapters::postgres_destruction_bridge::{
    FailClosedLegalDestructionBridge, PgLegalDestruction, PgLegalDestructionExternalFence,
};
pub use crate::adapters::postgres_destruction_fence::{
    FailClosedDestructionIamPort, FailClosedDestructionPurchasePort,
    FailClosedDestructionReleasePort, LEGAL_DESTRUCTION_FENCE_BLOCKERS, LegalDestructionIamPort,
    LegalDestructionPurchasePort, LegalDestructionReleasePort, PgCompanyPurchaseReader,
    PgLegalDestructionFence, PgLegalDestructionIamPort, PgScheduledLegalReader,
    destruction_history_requirements,
};

pub use crate::adapters::destruction_queued_authority::{
    CurrentLegalQueuedAuthority, LegalQueuedIdentity, read_legal_queued_authority,
};

/// Native same-unit retained-destruction authority for the composition
/// `execute_with_sources` mount. The caller supplies the real IAM/Commercial/Files
/// bridge; the unit and independent-review gates are owned here.
pub use crate::adapters::retention_execution::{
    AuthorizedLegalDestructionBridge, IndependentReviewFacts, LegalDestructionExecution,
    LegalRetentionUnit, PgIndependentReview, execute_with_sources, require_independent_review,
};
pub mod legal_enrollment_continuation;
pub mod native_lane_26;
pub mod native_processing_status;
pub mod native_r3_legal_portal;
pub mod native_r3_legal_portal_enroll;
pub mod native_r3_legal_portal_enroll_ports;
pub mod native_rule_impact;
pub mod native_r3_runtime_health {
    pub use crate::adapters::native_r3_runtime_health::*;
}

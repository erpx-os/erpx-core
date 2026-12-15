//! Native Finance hospitality tax documents: domain, use case, Postgres
//! repository and owner HTTP ingress for
//! `GET|POST /api/v1/holdings/{holding_slug}/hospitality-tax-documents`.
pub use crate::adapters::hospitality_tax_documents_backend::{
    BridgeHospitalityTaxDocumentsSessionPort, HospitalityTaxDocumentsBackend,
    HospitalityTaxDocumentsSession, HospitalityTaxDocumentsSessionContext,
    HospitalityTaxDocumentsSessionFuture, HospitalityTaxDocumentsSessionPort,
    HospitalityTaxDocumentsSessionResolver, UnavailableHospitalityTaxDocumentsSessionPort,
};
pub use crate::adapters::hospitality_tax_documents_http::{
    HospitalityTaxDocumentsHttpBackend, HospitalityTaxDocumentsHttpCommandRequest,
    HospitalityTaxDocumentsHttpFuture, HospitalityTaxDocumentsHttpState,
    HospitalityTaxDocumentsHttpTarget, HospitalityTaxDocumentsHttpViewRequest,
    HospitalityTaxDocumentsOriginPolicy, hospitality_tax_documents_router,
    hospitality_tax_documents_router_with_origin_policy,
};
pub use crate::adapters::hospitality_tax_documents_postgres::{
    PgTaxDocumentEnabledPort, PgTaxDocumentPorts, PgTaxDocumentRepository, TaxDocumentEnabledPort,
    UnavailableTaxDocumentEnabledPort,
};
pub use crate::application::hospitality_tax_documents::{
    DecisionFacts, HospitalityTaxDocuments, RecordFacts, TaxDocumentActor, TaxDocumentPorts,
    TaxDocumentRepository,
};
pub use crate::domain::hospitality_tax_documents::{
    Document as TaxDocument, Invoice as TaxDocumentInvoice, TaxDocumentCommand, TaxDocumentResult,
    TaxDocumentView,
};

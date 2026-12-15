//! Public surface for the native R3 Finance hospitality tax documents
//! (`GET|POST /api/v1/holdings/{holding_slug}/hospitality-tax-documents`).
//! Composition mounts the router per Holding and supplies the session
//! resolver, Holding pool and rollout port; consumers never import
//! adapter internals.
pub use crate::adapters::hospitality_tax_documents_backend::{
    BridgeHospitalityTaxDocumentsSessionPort, HospitalityTaxDocumentsBackend,
    HospitalityTaxDocumentsSession, HospitalityTaxDocumentsSessionContext,
    HospitalityTaxDocumentsSessionFuture, HospitalityTaxDocumentsSessionPort,
    HospitalityTaxDocumentsSessionResolver, UnavailableHospitalityTaxDocumentsSessionPort,
};
pub use crate::adapters::hospitality_tax_documents_postgres::{
    PgTaxDocumentEnabledPort, UnavailableTaxDocumentEnabledPort,
};
pub use crate::adapters::native_r3_hospitality_tax_documents::{
    HospitalityTaxDocumentsR3Target, hospitality_tax_documents_router_r3,
    hospitality_tax_documents_router_r3_with_origin_policy,
};
pub use crate::domain::native_r3_hospitality_tax_documents::{
    INVOICE_ID_PARAM, REVIEW_PERMISSION, ROUTE_PATH, cashier_permission, parse_invoice_id,
    read_permission,
};

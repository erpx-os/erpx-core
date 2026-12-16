//! Native Legal binary GET downloads (document originals, external
//! submissions) and the composition byte-store port.
//!
//! Composition mounts `legal_download_router` beside the auxiliary router
//! and binds `LegalByteStore` to the Files verified original store, exactly
//! like the portal `PortalByteStore`. Unbound, every store read fails
//! closed with `LEGAL_STORAGE_UNAVAILABLE`; provider conversion stays with
//! the document-provider owner (`LEGAL_PROVIDER_UNAVAILABLE`).
pub use crate::adapters::legal_downloads::{
    LegalByteStore, LegalDownloadBytes, LegalDownloadFuture, UnavailableLegalByteStore,
    download_document, download_submission,
};
pub use crate::adapters::legal_http_downloads::{
    LegalDocumentQueryWire, LegalDownloadHttpBackend, LegalDownloadHttpFuture,
    LegalDownloadHttpRequest, LegalDownloadHttpService, LegalDownloadHttpTarget,
    legal_download_router,
};

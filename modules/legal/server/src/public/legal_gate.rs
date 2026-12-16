//! Native Legal release-acceptance writes and document downloads.
//!
//! Composition mounts these owner ports on the exact registered Holding
//! targets and supplies the current Account session plus one serializable
//! Holding transaction. Release writes delegate to the
//! platform-administration owner; document originals delegate to the Files
//! canonical-original reader. Neither path falls back to TypeScript.
pub use crate::adapters::legal_http_document_download::{
    LegalDocumentDownloadHttpBackend, LegalDocumentDownloadHttpFuture,
    LegalDocumentDownloadHttpRequest, LegalDocumentDownloadHttpService,
    LegalDocumentDownloadHttpTarget, legal_document_download_router,
};
pub use crate::adapters::legal_http_release::{
    LegalReleaseCommandKind, LegalReleaseCommandReply, LegalReleaseHttpBackend,
    LegalReleaseHttpFuture, LegalReleaseHttpRequest, LegalReleaseHttpService,
    LegalReleaseHttpTarget, RELEASE_BODY_LIMIT, legal_release_router,
};
pub use crate::adapters::legal_http_submission_download::{
    LegalSubmissionDownloadHttpBackend, LegalSubmissionDownloadHttpFuture,
    LegalSubmissionDownloadHttpRequest, LegalSubmissionDownloadHttpService,
    LegalSubmissionDownloadHttpTarget, legal_submission_download_router,
};
pub use crate::adapters::postgres_legal_download::PgLegalDownload;
pub use crate::adapters::postgres_legal_submission_download::PgLegalSubmissionDownload;
pub use crate::application::legal_download::{
    LegalDownloadBytesFuture, LegalDownloadError, LegalDownloadFuture, LegalDownloadOriginalPort,
    LegalDownloadPorts, LegalDownloadProviderPort, download_legal_document,
};
pub use crate::application::legal_submission_download::{
    LegalSubmissionDownloadBytesFuture, LegalSubmissionDownloadError,
    LegalSubmissionDownloadFuture, LegalSubmissionDownloadOriginalPort,
    LegalSubmissionDownloadPorts, download_legal_submission,
};
pub use crate::application::release_acceptance::{
    LegalReleaseError, LegalReleaseFuture, LegalReleasePorts, review_legal_release,
    revoke_legal_release, submit_legal_release,
};
pub use crate::domain::legal_download::{
    DOCX_MEDIA_TYPE, LegalDownload, LegalDownloadSource, PDF_MEDIA_TYPE, attachment_link_required,
    content_disposition, document_disposed, document_frozen, document_integrity,
    download_not_found, parse_download_format,
};
pub use crate::domain::legal_submission_download::{
    LegalSubmissionDownload, LegalSubmissionDownloadSource, submission_attachment_link_required,
    submission_content_disposition, submission_disabled, submission_integrity,
    submission_not_found,
};
pub use crate::domain::release_acceptance::{
    legal_release_not_found, release_not_found, with_legal_scope,
};

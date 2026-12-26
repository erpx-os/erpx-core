//! Native Legal upload HTTP contract (`upload/{id}` raw bytes,
//! `items/{id}/executed-copies` multipart, `documents/{id}/ocr|verify`).
//!
//! Composition mounts the router, resolves the normal Account session
//! to `LegalAuxiliaryActor`, binds the Files staging ports, and calls
//! the `execute_*` pool entries on the serializable Holding
//! transaction unit. The fail-closed staging default refuses every
//! upload until the Files binding lands.
pub use crate::adapters::legal_http_uploads::{
    LegalUploadHttpCommand, LegalUploadsActorFuture, LegalUploadsCommandReply,
    LegalUploadsHttpBackend, LegalUploadsHttpCommandRequest, LegalUploadsHttpFuture,
    LegalUploadsHttpService, LegalUploadsHttpSessionRequest, LegalUploadsHttpTarget,
    MULTIPART_BODY_LIMIT, MultipartUpload, UPLOAD_BODY_LIMIT, legal_uploads_router,
    parse_multipart,
};
pub use crate::adapters::postgres_legal_uploads::{
    DocumentInspect, PgLegalUploads, execute_document_inspect,
    execute_document_inspect_with_purchase_controls,
    execute_document_upload, execute_document_upload_with_purchase_controls,
    execute_executed_copy_upload, execute_executed_copy_upload_with_purchase_controls,
    legal_uploads, legal_uploads_business_error,
};
pub use crate::application::legal_uploads::{
    DocumentUploadCommand, ExecutedCopyCommand, FailClosedLegalUploadStagingPorts,
    LegalUploadPorts, LegalUploadStagingPorts, execute_document_upload_command,
    execute_executed_copy_command, execute_inspect_command,
};

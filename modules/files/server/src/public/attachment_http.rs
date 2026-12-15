//! Owner-local HTTP routers for native Files attachment reads and commands.
//! The shared core also hosts the private shared owner content ingresses,
//! including the Generic link-content route.
pub use crate::adapters::attachment_http::{
    AttachmentBareUploadHttpRequest, AttachmentCommandHttpWithdrawRequest,
    AttachmentContentHttpByAttachmentRequest, AttachmentContentHttpByLinkRequest,
    AttachmentContentHttpReply, AttachmentCreateSetHttpRequest, AttachmentGenericBindHttpRequest,
    AttachmentLinkHttpRequest, AttachmentReadHttpBackend, AttachmentReadHttpFuture,
    AttachmentReadHttpListRequest, AttachmentReadHttpReply, AttachmentReadHttpStatusRequest,
    AttachmentReadHttpTarget, AttachmentReserveFileHttpRequest, AttachmentSetUploadHttpRequest,
    AttachmentUploadHttpRequest, PmsRecordBindHttpError, PmsRecordBindHttpRequest,
    attachment_bare_upload_router, attachment_content_router, attachment_create_set_router,
    attachment_generic_bind_router, attachment_link_router, attachment_list_content_router,
    attachment_read_router, attachment_read_router_without_withdraw,
    attachment_reserve_file_router, attachment_set_upload_router, attachment_upload_router,
    attachment_withdraw_router, content_http_reply, pms_record_bind_router,
};

/// Spec name for the generic reserve-file router (r18w02 §5.1.4): same
/// constructor as `attachment_reserve_file_router`, kept so composition
/// mounts can use the resource name beside `attachment_create_set_router`
/// and `attachment_link_router`. The lead may drop this alias at landing
/// and standardize on `attachment_reserve_file_router`.
pub use crate::adapters::attachment_http::{
    attachment_reserve_file_router as attachment_reserve_router,
};

//! Owner-local HTTP routers for native Files attachment reads and commands.
//! The shared core also hosts the private shared owner content ingresses,
//! including the Generic link-content route.
pub use crate::adapters::attachment_http::{
    AttachmentCommandHttpWithdrawRequest, AttachmentContentHttpByAttachmentRequest,
    AttachmentContentHttpByLinkRequest, AttachmentContentHttpReply, AttachmentCreateSetHttpRequest, AttachmentLinkHttpRequest, AttachmentReadHttpBackend,
    AttachmentReadHttpFuture, AttachmentReadHttpListRequest, AttachmentReadHttpReply,
    AttachmentReadHttpStatusRequest, AttachmentReadHttpTarget, AttachmentUploadHttpRequest, PmsRecordBindHttpError, PmsRecordBindHttpRequest, attachment_content_router, attachment_create_set_router, attachment_link_router, attachment_list_content_router, attachment_read_router,
    attachment_read_router_without_withdraw, attachment_upload_router, attachment_withdraw_router, content_http_reply, pms_record_bind_router,
};

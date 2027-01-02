use erpx_collaboration_server::public::social_http::{
    SocialHttpBackend, SocialHttpCommandRequest, decode_social_command,
};
use erpx_manage_erpx_server::public::beta_http_backend::BetaHttpActor;
use erpx_manage_erpx_server::public::beta_uploads::BetaUploadsRequest;
use erpx_manage_erpx_server::public::beta_uploads_backend::{
    BetaCommentUploadCancelPort, BetaCommentUploadCreatePort, BetaEditUploadCancelPort,
    BetaEditUploadCreatePort, BetaUploadsPortFuture, PgBetaUploadsBackend,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::Value;
use std::sync::Arc;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_SOCIAL_UNAVAILABLE",
        "The native Social upload service is unavailable.",
    )
}

pub struct BetaUploadsSocialPort {
    backend: Arc<dyn SocialHttpBackend>,
}

impl BetaUploadsSocialPort {
    pub fn new(backend: Arc<dyn SocialHttpBackend>) -> Self {
        Self { backend }
    }

    fn run<'a>(
        &'a self,
        request: &'a BetaUploadsRequest<'a>,
        operation: &'static str,
        id: &'a str,
        raw: Value,
    ) -> BetaUploadsPortFuture<'a, Value> {
        Box::pin(async move {
            let decoded = decode_social_command(operation, Some(id), None, &raw)?;
            let receipt = self
                .backend
                .command(SocialHttpCommandRequest {
                    host: request.host,
                    holding_slug: request.holding_slug,
                    headers: request.headers,
                    change: decoded.change,
                    input: decoded.input,
                    ordered_input: None,
                    key: CommandKey::new(request.key)?,
                })
                .await?;
            serde_json::to_value(receipt).map_err(|_| unavailable())
        })
    }
}

impl BetaCommentUploadCreatePort for BetaUploadsSocialPort {
    fn comment_upload_create<'a>(
        &'a self,
        request: &'a BetaUploadsRequest<'a>,
        _actor: &'a BetaHttpActor,
        post_id: &'a str,
    ) -> BetaUploadsPortFuture<'a, Value> {
        self.run(
            request,
            "social.comment.upload.create",
            post_id,
            serde_json::json!({}),
        )
    }
}

impl BetaCommentUploadCancelPort for BetaUploadsSocialPort {
    fn comment_upload_cancel<'a>(
        &'a self,
        request: &'a BetaUploadsRequest<'a>,
        _actor: &'a BetaHttpActor,
        draft_id: &'a str,
    ) -> BetaUploadsPortFuture<'a, Value> {
        self.run(
            request,
            "social.comment.upload.cancel",
            draft_id,
            serde_json::json!({}),
        )
    }
}

impl BetaEditUploadCreatePort for BetaUploadsSocialPort {
    fn edit_upload_create<'a>(
        &'a self,
        request: &'a BetaUploadsRequest<'a>,
        _actor: &'a BetaHttpActor,
        post_id: &'a str,
        expected_version: i64,
    ) -> BetaUploadsPortFuture<'a, Value> {
        self.run(
            request,
            "social.post.edit-upload.create",
            post_id,
            serde_json::json!({"expectedVersion": expected_version}),
        )
    }
}

impl BetaEditUploadCancelPort for BetaUploadsSocialPort {
    fn edit_upload_cancel<'a>(
        &'a self,
        request: &'a BetaUploadsRequest<'a>,
        _actor: &'a BetaHttpActor,
        draft_id: &'a str,
    ) -> BetaUploadsPortFuture<'a, Value> {
        self.run(
            request,
            "social.post.edit-upload.cancel",
            draft_id,
            serde_json::json!({}),
        )
    }
}

pub fn beta_uploads_backend(backend: Arc<dyn SocialHttpBackend>) -> PgBetaUploadsBackend {
    let port = Arc::new(BetaUploadsSocialPort::new(backend));
    PgBetaUploadsBackend::new()
        .with_comment_create_port(port.clone())
        .with_comment_cancel_port(port.clone())
        .with_edit_create_port(port.clone())
        .with_edit_cancel_port(port)
}

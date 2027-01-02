//! Public owner-local beta upload routes (`POST beta/comment-uploads`,
//! `POST beta/comment-uploads/{draft_id}`, `POST
//! beta/post-edit-uploads`, `POST beta/post-edit-uploads/{draft_id}`)
//! for composition binding.
pub use crate::beta_uploads::http::{
    BetaUploadsBackend, BetaUploadsCommand, BetaUploadsFuture, BetaUploadsRequest,
    BetaUploadsTarget, beta_uploads_router,
};

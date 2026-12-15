//! Public owner-local beta upload routes (`POST beta/comment-uploads`,
//! `POST beta/comment-uploads/{draft_id}`, `POST
//! beta/post-edit-uploads`, `POST beta/post-edit-uploads/{draft_id}`)
//! for composition binding.
pub use crate::adapters::beta_uploads::{
    BetaUploadsBackend, BetaUploadsCommand, BetaUploadsFuture, BetaUploadsRequest,
    BetaUploadsTarget, beta_uploads_router,
};

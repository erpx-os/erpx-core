//! Public production backend for the beta uploads router
//! (`PgBetaUploadsBackend`) and its four collaboration sub-ports.
pub use crate::adapters::beta_uploads_backend::{
    BetaCommentUploadCancelPort, BetaCommentUploadCreatePort, BetaEditUploadCancelPort,
    BetaEditUploadCreatePort, BetaUploadsPortFuture, PgBetaUploadsBackend, beta_uploads_actor,
};

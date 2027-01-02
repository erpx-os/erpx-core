//! Public production backend for the beta uploads router
//! (`PgBetaUploadsBackend`) and its four collaboration sub-ports.
pub use crate::beta_uploads::postgres::{
    BetaCommentUploadCancelPort, BetaCommentUploadCreatePort, BetaEditUploadCancelPort,
    BetaEditUploadCreatePort, BetaUploadsPortFuture, PgBetaUploadsBackend, beta_uploads_actor,
};

//! Owner-local HTTP ingress for POS product images (upload + byte serve).
pub use crate::adapters::images_http::{
    PosImagesHttpBackend, PosImagesHttpFuture, PosImagesHttpState, PosImagesHttpTarget,
    PosImagesServeRequest, PosImagesUploadRequest, pos_images_router,
};

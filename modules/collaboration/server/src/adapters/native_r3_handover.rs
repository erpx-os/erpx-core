//! Native HTTP ingress entry point for the handover routes:
//! `GET|POST /api/v1/holdings/{holdingSlug}/handover` (public) and
//! `GET|POST /api/v1/holdings/{holdingSlug}/feed/handovers` (native
//! transport).
//!
//! Deletion-bound port of the retained TS handler
//! (`products/apps/ui/src/routes/api/v1/holdings/[holdingSlug]/handover/route.ts`).
//! No business logic is duplicated here: both handlers are reused from
//! `crate::adapters::social_http` — `read_handover_view` (retained
//! `handoverView` projection in `handover_view`, facts through the
//! composition port in `social_handover_facts`, failing closed `503`
//! while unbound) and `publish_handover` (`social.handover.publish`
//! wire decode + PG owner command). The public branch keeps the TS
//! wrapper order (strict origin, then the publish-key rule from
//! `crate::domain::native_r3_handover`) and canonical destination links.
//!
//! Mounting note for the lead: `social_router` already registers these
//! exact two routes (`social_http.rs`). Merge this router **instead of**
//! relying on that registration, never both — axum panics on a duplicate
//! route at startup. Safe options: (a) keep `social_router` merged and
//! leave this entry point unwired, or (b) move the two registrations out
//! of `social_http::social_router` and merge this router. Session/actor
//! facts stay behind gateway-attested context headers; the composition
//! facts binding (`SocialHandoverBackend`) is lead-owned.
use crate::adapters::social_http::{SocialHttpState, SocialHttpTarget};
use crate::domain::native_r3_handover::{NATIVE_HANDOVER_PATH, PUBLIC_HANDOVER_PATH};
use erpx_platform_runtime_server::public::http_support::{
    routing::{get, post},
    Router,
};
use erpx_platform_shared_server::public::BusinessError;
use std::sync::Arc;

pub use crate::adapters::social_http::{publish_handover, read_handover_view};

/// Handover-only router over the shared social HTTP state: the same two
/// registrations `social_router` carries, nothing else.
#[allow(dead_code)]
pub fn native_r3_handover_router(targets: Vec<SocialHttpTarget>) -> Result<Router, BusinessError> {
    let state = SocialHttpState::new(targets)?;
    Ok(Router::new()
        .route(
            NATIVE_HANDOVER_PATH,
            get(read_handover_view).post(publish_handover),
        )
        .route(
            PUBLIC_HANDOVER_PATH,
            get(read_handover_view).post(publish_handover),
        )
        .with_state(Arc::new(state)))
}

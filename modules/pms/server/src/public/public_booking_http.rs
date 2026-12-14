//! Public owner port for the anonymous public booking ingress
//! (`GET|POST /api/public/booking/{holding_slug}/{action}`).
//!
//! Stable re-exports for composition. The router owns the retained
//! route guards (kill-switch, origin, bounded body, rate-limit keys,
//! token collapse, public headers) and dispatches to the existing
//! `PmsHttpBackend` public producers; composition binds one target per
//! Holding and mounts [`public_booking_router`].

pub use crate::adapters::public_booking_http::{
    PUBLIC_BODY_LIMIT, PublicBookingTarget, public_booking_router,
};

//! Public owner port for the anonymous Marketing public-form ingress
//! (`GET|POST /api/public/marketing/{holding_slug}/{form_id}`).
//!
//! Stable re-exports for composition. The router owns the retained
//! Forms-route ingress guards and delegates GET to the presentation
//! backend and POST to the submission backend; composition binds one
//! target per Holding and mounts [`router`].

pub use crate::public_forms::adapters::native_public_marketing::{
    PublicPoolEntry, Target, router, router_unmounted, router_with_pools,
};

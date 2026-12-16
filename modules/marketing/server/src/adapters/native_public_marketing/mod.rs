//! Native anonymous Marketing public-form ingress on the exact public
//! route: `GET|POST /api/public/marketing/{holding_slug}/{form_id}`.
//!
//! The GET delegates to the `native_public_presentation` owner backend
//! and the POST to the `native_public_submission` owner backend; this
//! module owns only the retained Forms-route ingress guards (bounded
//! ids, query rejection on POST, exact Origin, JSON content type,
//! idempotency key, Cloudflare-edge IP, bounded UTF-8 body, unknown
//! member rejection and the raw UTF-8 field bounds) plus the
//! host-derived `versioned` pin. Composition binds one [`Target`] per
//! Holding and mounts [`router`]; the unmounted router fails closed.
pub mod backend;
pub mod http;

pub use backend::{PublicPoolEntry, router_with_pools};
pub use http::{Target, router, router_unmounted};

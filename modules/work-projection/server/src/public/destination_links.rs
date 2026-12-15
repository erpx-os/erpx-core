//! Public owner port for destination-link decoration
//! (`canonicalDestinationLinks`/`canonicalUiHref`).
//!
//! Stable re-exports for composition: mount around the public
//! booking/marketing ingress JSON responses (and any other retained-path
//! route whose TS replacement delegated decoration to
//! `canonicalDestinationLinks({data})`). PENDING: one
//! `pub mod destination_links;` line in `public/mod.rs` (sibling-owned at
//! wave-3 time; lead adds it with the mount).

pub use crate::domain::destination_links::{
    canonical_destination_link, canonical_destination_links, canonical_envelope, canonical_ui_href,
};

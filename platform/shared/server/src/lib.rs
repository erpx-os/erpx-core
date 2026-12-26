//! Portable shared primitives. Business owners enter through the public facade.

mod adapters;
mod application;
mod domain;
#[cfg(feature = "edge-identity")]
pub mod edge_identity;
pub mod public;

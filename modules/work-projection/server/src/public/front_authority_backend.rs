//! Public owner port for the Front authority backend: the S1 legs of
//! `FrontCatchAllBackend` bound to the Organization, Identity, and
//! Work Projection owner executors. Composition constructs one
//! [`FrontAuthorityBackend`] and delegates the authority ports to it;
//! all other ports keep their fail-closed trait defaults.

pub use crate::adapters::front_authority_backend::FrontAuthorityBackend;

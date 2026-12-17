//! Native Customer Authority owner.
//!
//! The qualified slices are the source-bound customer access request/decision
//! command and its bounded workspace/detail read, the native customer-access
//! sources read with its sqlx/axum router, the customer duplicate
//! review request/decision/reopen/merge commands with their HTTP router, and
//! the customer identity request/change workspace with its HTTP router, and the
//! verified external portal-session customer proof consumed by Support and
//! portal private files, the sales customer review counts read with its
//! sqlx execution and axum router, and the verified-customer portal binding
//! scope/attachment facts/withdraw proof with its purchase gate, sqlx
//! execution and axum router. Portal invitations/enrollment, portal support threads and
//! the portal binding backend are native; only the Composition mount of the portal
//! binding router remains pending.
mod adapters;
mod application;
mod domain;
pub mod public;

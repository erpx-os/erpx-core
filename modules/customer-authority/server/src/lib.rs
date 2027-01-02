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
mod access;
mod access_sources;
mod duplicates;
mod identity;
mod executive;
mod sales_review_counts;
mod portal_session;
mod portal_enrollment;
mod portal_signup;
mod portal_invitations;
mod portal_invitation_delivery;
mod portal_binding;
mod portal_support_threads;
mod portal_support_commands;
mod portal_evidence;
mod portal_read;
mod portal_commerce_locks;
mod customer_authority_wave3;
pub(crate) mod shared;
mod native_lane_35;
pub mod public;

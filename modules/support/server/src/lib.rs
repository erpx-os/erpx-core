#![forbid(unsafe_code)]
mod application;
mod domain;
mod adapters;
pub mod public;
#[cfg(test)]
#[allow(dead_code)]
#[path = "../../../../tests/support/rust-postgres.rs"]
pub(crate) mod pg_fixture;

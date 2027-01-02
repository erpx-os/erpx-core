//! Public surface for the owner-local native Assets read plans.
//!
//! Implementation lives in `crate::read::registry`; every public name is
//! re-exported unchanged so existing_callers (`erpx_assets_server::public::native_read::*`) need no edits.

pub use crate::read::registry::*;

#![forbid(unsafe_code)]
//! Brand owner: versioned identity drafts, independent publication, category
//! locks, Branding profiles/media and the Company storefront projection. Domain
//! decisions are pure; adapters own SQL and the caller owns the transaction.
pub(crate) mod branding;
pub(crate) mod identity;
pub(crate) mod management_guards;
pub(crate) mod metrics;
pub(crate) mod read_sql;
pub(crate) mod workspace_choices;
pub mod public;

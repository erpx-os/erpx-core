//! Public owner port for the native anonymous Marketing public-form submission.
//!
//! Stable re-exports for composition. The pool-backed unit is the authority;
//! the HTTP router is mounted by composition behind the same-unit purchase
//! witness. No TypeScript implementation backs this operation. Backend prep:
//! composition adapts `ERPX_NATIVE_MARKETING_PUBLIC_CONFIG` to
//! [`MarketingPublicConfig`] (or uses [`UnmountedMarketingPublicConfig`] for
//! the fail-closed default) and mounts
//! [`PublicSubmissionBackend::router`] / [`router_from_config`]; each Holding
//! binds its own pool-backed [`PgBackend`] over `submit_on_connection`.

pub use crate::public_forms::adapters::native_public_submission::{
    Backend, Body, Form, MarketingPublicConfig, PgBackend, PgUnit, PublicHolding,
    PublicSubmissionBackend, Receipt, Refs, Request, StaticMarketingPublicConfig, StoredReceipt,
    SubmissionFuture, SubmissionRequest, Target, Unit, UnmountedBackend,
    UnmountedMarketingPublicConfig, Wire, parse_wire, refs, router, router_for_holdings,
    router_from_config, router_unmounted, submit, submit_on_connection,
};

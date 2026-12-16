//! Native anonymous Marketing public-form submission.
//!
//! The owner now re-derives tenant, version, consent, presentation,
//! rate-limit and receipt inside one caller-owned serializable transaction
//! and writes candidate + engagement + receipt with the registered owner
//! statements. No TypeScript writer or SQL remains for this operation and
//! there is no fallback: composition binds the purchase-wrapped backend and
//! mounts `router`; until then the route fails closed with 503.
pub mod application;
pub mod backend;
pub mod domain;
pub mod http;
pub mod postgres;

pub use application::{Receipt, Request, StoredReceipt, Unit, submit};
pub use backend::{
    MarketingPublicConfig, PublicHolding, PublicSubmissionBackend, StaticMarketingPublicConfig,
    UnmountedMarketingPublicConfig, router_for_holdings, router_from_config,
};
pub use domain::{Body, Form, Refs, Wire, parse_wire, refs};
pub use http::{
    Backend, SubmissionFuture, SubmissionRequest, Target, UnmountedBackend, router,
    router_unmounted,
};
pub use postgres::{PgBackend, PgUnit, submit_on_connection};

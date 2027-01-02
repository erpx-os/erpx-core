//! Native anonymous Marketing public-form presentation (the GET family).
//!
//! The owner now re-derives the active consented form, its exact content
//! revision and approved creative readiness inside one caller-owned
//! transaction and re-reads to fail closed on drift. No TypeScript loader
//! remains for this operation and there is no fallback: composition binds
//! the purchase-wrapped backend and mounts `router`; until then the route
//! fails closed with 503. The POST submission family lives in
//! `native_public_submission`; the raw source read in `native_public_form`.
pub mod application;
pub mod domain;
pub mod http;
pub mod postgres;

pub use application::{load, Unit};
pub use domain::{
    form_value, presentation_value, provider_value, ContentRow, MediaRow, ProviderRow,
};
pub use http::{router, router_unmounted, Backend, PresentationFuture, Target};
pub use postgres::{
    load_on_connection, provider_on_connection, readiness_on_connection, PgBackend, PgUnit,
};

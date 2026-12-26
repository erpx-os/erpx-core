//! Owner-local native execution for the committed Quality read family.
//!
//! A registered Holding target binds one owner reader. The router accepts only
//! a closed read kind and its positional values; the reader executes the
//! owner's allow-listed statement on that Holding pool and returns the typed
//! rows. No SQL, predicate or projection is accepted from the wire and no
//! TypeScript reader is consulted on this path.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{
    FailClosedQualityReadActorPort, QualityRead, QualityReadActorFuture, QualityReadActorPort,
    QualityReadFuture, read_rows,
};
pub use domain::{
    QualityReadQuery, forbidden, invalid, missing, numeric_overflow, unavailable, valid_host,
    valid_slug,
};
pub use http::{
    NativeQualityReadTarget, router_for_holdings, router_for_holdings_with_actor, router_with_actor,
    router_with_reader, router_with_readers, router_with_readers_and_actor,
};
pub use postgres::PgQualityRead;

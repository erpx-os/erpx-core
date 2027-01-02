//! Native owner slice for the `GET .../people` directory list served by the
//! `products/people/ui/src/routes/api/v1/holdings/[holdingSlug]/people/route.ts`
//! family. The axum owner executes the Company-scoped statement with sqlx,
//! validates and shapes the response in Rust, and no TypeScript prepare/batch
//! fallback is part of this slice.
//!
//! Composition and the Next route deletion are lead-owned; this module owns
//! only the slice and its public constructors.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{ListFuture, ListPeopleQuery, PeopleListRead, list_people};
pub use domain::{
    MAX_ROWS, PersonListRow, conflict, filter, forbidden, invalid, missing, unauthenticated,
    unavailable, valid_id,
};
pub use http::{
    PeopleListHttpBackend, PeopleListHttpRequest, PeopleListScope, PeopleListTarget,
    composed_people_list_router,
};
pub use postgres::{
    PgPeopleListPurchase, PgPeopleListRead, SQL_ORACLE_SHA256, SQL_PEOPLE_LIST,
    read_authorized_on_connection,
};

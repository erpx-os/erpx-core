//! Pg-backed people-core `IamOverviewPort` (see the owner adapter
//! module): composition supplies it as the `iam` field of
//! `PeopleCorePorts` over `pg_ports`.
pub use crate::adapters::iam_overview_pg::PgIamOverview;

//! Composition-ready IAM overview sources: lane-45 session-list
//! injection for the console `ownSessions` read and lane-11
//! directory/role shaping inputs (see the owner adapter module).
pub use crate::adapters::iam_overview_sources::{
    ConsoleReadsWithSessions, ConsoleSessionSource, Lane11ConsoleShaping, Lane45SessionSource,
    PgConsoleSessionSource,
};

//! Native Organization roster read contract.
//!
//! Consumers use these named exports; no SQL relation or private adapter type
//! escapes the crate. The roster pair is bounded to the same transaction that
//! authorizes the workspace read.
pub use crate::roster::postgres::PgOrganizationRoster;
pub use crate::roster::application::{
    OrganizationRosterRead, OrganizationRosterRepository, read_organization_roster,
};

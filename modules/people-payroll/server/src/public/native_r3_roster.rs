//! Native R3 People roster owner ports, sqlx execution and router.
//! Composition mounts `router`; no TypeScript SQL remains in the
//! People-owned roster read branches.

pub use crate::adapters::native_r3_roster::*;
pub use crate::application::native_r3_roster::{
    PgRosterCommandPort, PgRosterGuardPort, PgRosterPurchasePort, PgRosterReceiptPort,
    RosterCommitRequest, RosterGuardPort, RosterPortFuture, RosterReceiptPort, RosterReceiptScope,
};
